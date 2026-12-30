# Agent isolation with microVMs

Research checked 2026-12-30. Use **Firecracker on Linux** and **Tart on Apple silicon** when TurboPaseo needs to own the guest, its disks and a resumable session. Start with **Docker Sandboxes on Windows**. Keep WSL2 plus Firecracker as an explicit option on machines that pass a nested KVM test.

For the **same local CLI and RAM resume on all three systems**, evaluate [smolvm](https://github.com/smol-machines/smolvm) first. It has the closest feature match, including a Linux guest on Windows. For the same packaged coding-agent experience, [Docker Sandboxes](https://docs.docker.com/sandboxes-cli/) handles more of the tooling and authentication. Only its cloud service preserves processes across stop. A remote Linux executor hides host OS differences almost completely when sending the checkout off the machine is acceptable.

[All documentation](../README.md) · [Try a job](#try-a-local-job) · [Comparison](#cross-os-abstraction-and-suspend-support) · [Lifecycle design](#proposed-lifecycle) · [Roadmap](#roadmap-and-acceptance-tests)

## Try a local job

TPUI runs a non-interactive guest command for each prompt in an existing local workspace. Use a one-shot job or [keep a smolvm machine](#keep-a-smolvm-machine). Prepare the runtime first. A successful check finds prerequisites and a responding CLI. It does not attest the guest, run the harness or validate credentials.

1. Choose a backend from the setup table. Use a disposable repository with no secrets for the first run.
2. Open **Settings → Experimental** at the Experimental level. Enable **Run agents in microVMs**. Select a backend and choose **Check again** after installation or changing a launcher path.
3. Choose **Protect host** or **Read-write**. Protect host gives the guest a private copy or a read-only share. Read-write lets it change and delete host files. Both can expose hidden files, Git metadata and project configuration.
4. Choose **Allow** for runtime networking defaults or **Offline** to require a guest without external networking. Host-side image pulls, runtime authentication and diagnostics can still use the network.
5. Enter the guest command as a JSON array of strings. Include the harness's non-interactive subcommand and any end-of-options marker it needs. TPUI appends the text prompt as one argument. Keep credentials out of arguments, which can appear in process listings. Set the image for an OCI backend.
6. Open **New agent** in the workspace, select **New microVM agent**, review the folder and resolved backend, and click **Run in microVM** for a one-shot job. Try asking the agent to list the repository root. The panel reports the exit result and keeps the draft on failure. Check the host diff before using any edited project.

The VM panel takes text only. It uses a separate draft and bypasses daemon chat, profiles, aliases, attachments, subscription switching and history. Existing chats and the normal send button keep their usual behavior. The panel shows the tail of output after exit. Jobs have a 30-minute execution limit. Keep TPUI open. Check the runtime for leftovers after an interruption or timeout. Closing the preview loses its in-memory result. Files in disposable disks and clones disappear at cleanup.

| Adapter | Setup and scope in TPUI |
| --- | --- |
| Auto | Chooses the first detected backend compatible with the policies, in order smolvm, Firecracker, Tart, Docker Sandboxes, Apple container, then Linux Podman with krun. Check the selected image and identity. A failed launch never retries a different backend or submits a normal chat. |
| Firecracker | Supply `firecracker` on PATH, writable KVM, GNU tar, and the [guest bundle](#firecracker-guest-bundle). Protect host only. Allow attaches a preconfigured TAP device if named. Otherwise the guest has no network. |
| Tart | On an Apple silicon host with macOS 14 or later prepare a stopped local base named `tp-agent`, the [Tart Guest Agent](https://github.com/cirruslabs/tart-guest-agent), a harness on its PATH and `/usr/bin/env -C`. A macOS guest mounts the named share at `/Volumes/My Shared Files/workspace`. Configure that same automount in a Linux guest. The preview requires Allow. |
| Docker Sandboxes | Install [sbx](https://docs.docker.com/sandboxes-cli/install/), sign in, configure network policy and credentials, then run `sbx diagnose`. The first command element is a built-in agent name. Use a main Git checkout for [clone mode](https://docs.docker.com/sandboxes-cli/usage/) under Protect host. Linked worktrees need another adapter or explicit write access. Offline is unavailable. |
| smolvm | Check `smolvm machine ls`. Supply a trusted image with the harness. Both modes mount the project at `/workspace` with `:ro` for Protect host. Allow uses `--net --block-private`. Offline omits both flags. |
| Apple container | Start the [container services](https://github.com/apple/container/blob/main/docs/command-reference.md) on a supported Mac. Supply a trusted image. Offline selects `--network none`. |
| libkrun | On Linux install Podman and the krun OCI runtime. Preload a trusted image. TPUI specifies the runtime path, disables proxy forwarding and automatic pulls, and uses a private network namespace without external connectivity for Offline. |
| Edera and Lima | TPUI checks `protect zone list` and `limactl list` respectively. These need site-specific provisioning. Use Custom with an audited wrapper that creates a zone or dedicated instance, enforces policy and cleans up. |
| Custom | Supply an absolute path to a trusted host executable (`.exe` on Windows) and a JSON array of extra arguments. Check again. TPUI appends `--workspace PATH --mount read-only\|read-write --network offline\|allow -- PROGRAM ARGS… PROMPT`. The wrapper must reject unsupported policies. The badge indicates the requested launcher. TPUI cannot verify its isolation. |

The host launcher receives a cleared environment with only OS profile, search path, runtime-directory and temporary-directory variables restored. TPUI passes no host secret variables or SSH agent socket to the guest. Runtimes can read their own profiles, use credentials from the OS keychain and expose integrations. Check those settings separately. Docker jobs turn off the shared skills store and static MCP servers. A trusted launcher itself runs with the user's host permissions.

### Set smolvm limits

In **Settings → Experimental**, select smolvm or use Auto when it resolves to smolvm. Set **Default session** to **One-shot** or **Persistent**. Adjust each slider or use its reset button. The same limits are available under **Size of new machines** in the launcher. TPUI shows binary units, so 1 GB is 1024 MiB.

| Setting | Default | TPUI range | smolvm flag |
| --- | --- | --- | --- |
| CPUs | 2 | 1 to 16 vCPUs | `--cpus` |
| Memory | 2 GB | 0.5 to 32 GB | `--mem` |
| Disk | 10 GB | 1 to 128 GB | `--storage` |

TPUI passes these limits to `machine run` and `machine create`. **Disk** sets the capacity for image layers and guest data. It does not cap writes to a shared host folder or the space used by RAM snapshots. The status of a persistent machine shows its limits. Changing defaults leaves that machine unchanged.

[Manager](../../plugins/paseo-manager/README.md#action-reference) can inspect runtimes and machine status, configure defaults and manage an existing local session.

### Keep a smolvm machine

With **Auto** or **smolvm** selected, open **New microVM agent** and choose **Persistent**. Use a version that supports `machine create --label` and `machine ls --json`. TPUI tracks one machine per canonical project folder. The machine keeps its state when you leave the panel or close TPUI.

1. Select **Create and start** for a new machine. Use a trusted image whose default workload is safe to start. If TPUI already has a record for the folder, it checks `smolvm machine ls --json` and attaches to the matching machine.
2. When the status reads **Running**, choose **Run in microVM**. Each prompt starts a new `machine exec` in `/workspace`. Guest files and background processes can persist between prompts. The harness controls its own conversation history.
3. Choose **Suspend** between commands. Wait for **Suspended** before leaving. Return to the same folder and mode and choose **Resume**. A **Stopped** machine offers **Start**, which boots from disk without restoring RAM.
4. To remove the machine, choose **Destroy** and confirm **Destroy machine**. This deletes guest disks and saved RAM. It leaves edits to shared host files in place.

TPUI probes for [RAM pause and resume](https://github.com/smol-machines/smolvm/blob/main/docs/pause-resume.md) and starts compatible machines with `--branchable`. **Suspend** uses `machine pause`. Host-backed image layers such as an unpacked root directory can prevent capture. Use a compatible image archive instead. Saved RAM can contain secrets. The shared host directory can change while the machine is suspended.

After an interruption or external change, choose **Check again** beside its status. TPUI checks the ownership label, mount and network policy before each operation. After an interrupted create, TPUI also checks the resource limits before adopting the machine. If the machine is gone, TPUI clears its private record. If the selected image or access settings change, restore the original settings or destroy the machine before creating another. Settings changes do not revoke a running machine's existing access. A failed resume never triggers a fresh boot.

### Firecracker guest bundle

The current adapter expects a bootable Linux image for the host architecture. Use a clean, dedicated image and an isolated test account. This direct VMM invocation lacks the production jailer and resource controls described below.

1. Place a compatible uncompressed kernel at `~/.config/tpui/firecracker/vmlinux` and an ext4 root image at `~/.config/tpui/firecracker/rootfs.ext4`. Follow the [kernel and disk requirements](https://github.com/firecracker-microvm/firecracker/blob/main/docs/getting-started.md). Include serial console, virtio MMIO, block and ext4 support. Keep the bundle outside the workspace.
2. Install Bun, GNU tar, the harness and [the guest runner](../../scripts/microvm-guest.ts) **in the image**. Give a dedicated guest user an empty writable `/workspace` and read access to `/dev/vdb` and `/dev/vdc`. Do not put reusable secrets in the image.
3. Configure guest init to run `bun /opt/tpui/microvm-guest.ts` once after both devices appear. Route stdout and stderr to `/dev/ttyS0`. Power off on success or failure. Disable other serial login sessions. If using TAP, provision the interface, guest addressing, firewall and credential proxy separately.
4. Verify the result with a harmless offline command such as `["/usr/bin/printf","%s"]` and a short text prompt. The returned serial output should contain the prompt. Then switch to a non-interactive agent with a reachable endpoint or local inference.

TPUI copies the root disk for each run. It supplies a tar archive of the workspace on a read-only second drive and a sector-padded JSON request on a read-only third drive. The archive stays on one filesystem. The guest extracts it locally and prints the job ID and exit status to the console. A missing status fails the job. The guest controls its own output, so an exit record is not proof of trustworthy work. Budget free space for the copied disk and archive on the host and the unpacked checkout inside the disk.

## Cross-OS abstraction and suspend support

A **live pause** stops execution while the host still holds RAM. A **saved machine** restores running processes from RAM and device state paired with the same disks. **Disk persistence** boots new processes. A snapshot of guest memory cannot roll back a shared host directory, an external service or an expired credential. For host upgrades specifically, see [agent suspension](agent-suspend-research.md).

Boot figures below are upstream claims, with differing endpoints and cached inputs. “Measure” means no comparable guarantee for a usable agent. Include first pull, provisioning, workspace transfer, guest readiness and sign-in when measuring a cold launch. None of these figures is a TPUI benchmark.

| Option | Cross-OS abstraction and actual isolation boundary | VM suspend, resume and snapshots | Boot evidence or dominant cost |
| --- | --- | --- | --- |
| [Firecracker](https://firecracker-microvm.github.io/) | Linux KVM, one guest kernel per VMM. WSL2 only through working nested KVM. Low host abstraction. | [Pause and full or differential RAM snapshots](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/snapshot-support.md). Preserve disk files separately. | Upstream cites under 125 ms for a minimal VM. Image copies and agent startup add time. |
| [Tart](https://tart.run/quick-start/) | One Apple Virtualization.framework VM per clone, macOS or Linux guest. Apple silicon only. | [Suspendable configuration](https://github.com/cirruslabs/tart/blob/main/Sources/tart/Commands/Run.swift) saves machine state. [Tart 2.42](https://github.com/cirruslabs/tart/releases/tag/2.42.0) adds Linux support with stable identity. | Measure clone, full guest boot and guest agent handshake separately. A first image can be many GiB. |
| [smolvm](https://github.com/smol-machines/smolvm) | One CLI and node API for Linux KVM, Apple silicon Hypervisor.framework and Windows x64 WHP. Separate Linux kernel per machine. | [Branchable machines](https://github.com/smol-machines/smolvm/blob/main/docs/pause-resume.md) save RAM, disk and execution state. [Windows](https://github.com/smol-machines/smolvm/blob/main/docs/limitations.md) supports pause and resume. Live branching requires freezing the source. Active virtiofs DAX mappings can block capture. | Project reports subsecond boot. Measure image unpack and first mount separately. |
| [Docker Sandboxes](https://docs.docker.com/sandboxes/architecture/) | One CLI across supported desktop systems. A local microVM per sandbox with a separate Linux kernel and Docker Engine. | [Local stop](https://docs.docker.com/sandboxes/lifecycle/) retains files. A template snapshots image contents. [Cloud stop](https://docs.docker.com/reference/cli/sbx/stop/) suspends RAM and disk under the same ID, subject to lifetime and host failure. | Measure first kit pull and subsequent starts separately. Attaching to a running session avoids boot. |
| [Edera Protect](https://docs.edera.dev/technical-overview/architecture/overview/) | Common cluster interface from any client. Linux nodes boot a Xen-derived type-1 hypervisor. Each zone has a kernel, normally one pod per zone. | [Protect 1.13](https://docs.edera.dev/reference/cli/v1.13.0/) offers zone suspend/resume and gated export/import of memory, vCPUs, devices and workloads. Preserve referenced images and external storage. | Measure zone launch on a ready node separately from node provisioning and image pull. |
| [Cloud Hypervisor](https://www.cloudhypervisor.org/) | Linux VMM with KVM or MSHV. Windows guest support does not make it a native Windows desktop launcher. | [Pause, snapshot and restore](https://github.com/cloud-hypervisor/cloud-hypervisor/blob/main/docs/snapshot_restore.md) include RAM and device state. Retain backing disks and validate external devices. | Project reports under 100 ms to userspace with direct kernel boot. |
| [libkrun](https://github.com/libkrun/libkrun), [krun](https://github.com/containers/crun/blob/main/krun.1.md), [krunvm](https://github.com/libkrun/krunvm) | Shared library on KVM and Apple silicon HVF. Windows WHP work is evolving. krun is a Linux OCI runtime. krunvm wraps images and Buildah. | No common durable resume contract across these front ends. Check [upstream snapshot work](https://github.com/libkrun/libkrun/issues/748) separately from downstream forks. | Measure initialization of the minimal guest and image preparation. |
| [muvm](https://github.com/AsahiLinux/muvm) | Linux desktop integration via libkrun. Multiple applications can share the guest. | Reusing a running guest preserves processes only while it lives. | Measure first boot separately from dispatch to an existing guest. |
| [Podman Machine](https://docs.podman.io/en/latest/markdown/podman-machine.1.html) | Common CLI over Linux QEMU, Mac virtualization providers and Windows WSL2 or Hyper-V. Containers share the machine kernel by default. | Machine stop/start retains disk. No portable RAM save through that interface. | Measure first machine provisioning, then warm container starts. |
| [Kata Containers](https://github.com/kata-containers/kata-containers/blob/main/docs/hypervisors.md) | OCI or Kubernetes on Linux nodes. Usually a VM per pod with QEMU, Cloud Hypervisor or Firecracker. | A VMM snapshot or VM template alone cannot restore the surrounding pod, volumes and network. Check [runtime support](https://github.com/kata-containers/kata-containers/issues/13754). | Measure runtime shim, guest agent, volume setup and CNI. |
| [Virtualization.framework](https://developer.apple.com/videos/play/wwdc2023/10007/) and [apple/container](https://github.com/apple/container) | Native Mac framework or a Linux VM per OCI container on Apple silicon. | Framework save/restore depends on device support. Container stop/start offers no general RAM restore API. | [Containerization](https://github.com/apple/containerization) reports subsecond starts with an optimized kernel. |
| [Lima](https://lima-vm.io/docs/config/vmtype/) | Common CLI, different drivers. QEMU on Linux, VZ or QEMU on macOS, WSL2 driver on Windows. A dedicated instance is the boundary. | [Snapshot rules](https://lima-vm.io/docs/config/snapshots/) allow RAM and devices for running QEMU instances without mounts. Stopped snapshots are disk only. Check driver support. | Measure image setup, cloud-init and SSH readiness. |
| [OrbStack](https://docs.orbstack.dev/architecture) | Mac only. Machines share a Linux kernel inside the outer VM. | Persistent machine storage and idle management give no per-agent RAM checkpoint guarantee. | Measure outer VM start and machine dispatch separately. |
| [Hyper-V](https://learn.microsoft.com/en-us/virtualization/hyper-v-on-windows/user-guide/checkpoints) | Windows-specific management, one full VM per agent. | Save state and standard checkpoints include RAM. Production checkpoints use filesystem or application consistency and boot fresh. | Measure guest boot or saved-state read and service reconnect. |
| [WSL2](https://learn.microsoft.com/en-us/windows/wsl/wsl2-faq) | Shared utility VM. A distribution alone lacks a per-agent kernel. Nested Firecracker adds one. | Export/import keeps files. Only the nested VMM supplies per-agent RAM restore here. | Add WSL cold start to the inner VM budget. |
| [Windows Sandbox](https://learn.microsoft.com/en-us/windows/security/application-security/application-isolation/windows-sandbox/) | Disposable Windows guest on supported Windows editions. No Linux guest parity. | Closing discards state. A restart within a session differs from saved RAM. | Measure desktop launch and bootstrap. |
| [QEMU](https://www.qemu.org/docs/master/system/images.html) | Similar CLI on all three, different devices and acceleration with KVM, HVF or [WHPX](https://www.qemu.org/docs/master/system/whpx.html). | `savevm` and `loadvm` support RAM and disks with compatible machine, storage and devices. Validate the exact accelerator, particularly WHPX. | Measure firmware, OS boot and guest service. |
| [Sortie](../../plugins/sortie/README.md) | Uniform remote session controls. Boundary depends on the provider, from a dedicated VM to a container or existing SSH account. | `pause` and `resume` can control a provider turn or pod. Require independent evidence before promising RAM continuity. | Measure queue, provisioning, SSH and transfer. Reattaching avoids provisioning. |

## Operational tradeoffs

A VM protects the host kernel from guest system calls. Each mount, bridge, forwarded socket and host-side helper expands what the agent can reach. The table separates what a runtime provides from what its operator must build. License labels describe the runtime sources or distribution. Guest operating systems, firmware, images and services have separate terms.

### Linux and cluster runtimes

Choose a small VMM when the operator can maintain the guest. Choose an orchestrator when scheduling, image policy and per-pod storage already exist.

| Runtime | Workspace, network and credentials | Prerequisites, benefits and costs |
| --- | --- | --- |
| [Firecracker](https://github.com/firecracker-microvm/firecracker) | Use block devices, a checkout in the guest or a bounded transfer over [vsock](https://github.com/firecracker-microvm/firecracker/blob/main/docs/vsock.md). The stock API has no general virtiofs share. Omit the NIC for offline or provision TAP, routing and a filtering proxy. Keep tokens behind the proxy. | Linux x86-64 or arm64 with KVM. Small device set and explicit snapshots. Maintain kernel, rootfs, jailer, network and supervisor. Apache-2.0. |
| [Cloud Hypervisor](https://github.com/cloud-hypervisor/cloud-hypervisor) | Block devices or virtiofsd, TAP and vsock. Use a scoped credential broker. Test the external filesystem daemon's state before promising restore with a live share. | Richer device support and hotplug increase integration work. Prefer it when virtiofs matters more than the smallest possible device set. Review [Apache and BSD components](https://github.com/cloud-hypervisor/cloud-hypervisor/tree/main/LICENSES). |
| [Edera](https://docs.edera.dev/support/faq/) | Provision pod volumes and network policy at the cluster boundary. Limit service-account permissions, block cloud metadata and explicitly constrain egress. The [zone boundary](https://docs.edera.dev/technical-overview/security/security-model/) trusts the creating specification. | Install the hypervisor and Linux control plane on a supported node. Paravirtualization can work without exposed hardware virtualization. Dedicated kernels suit mutually untrusted pods. Requires fleet and boot management. Check vendor access, licensing and snapshot feature entitlement separately from Xen licensing. |
| [Kata](https://github.com/kata-containers/kata-containers) | Use containerd or CRI-O with a dedicated runtime class. Map CSI volumes via block devices or virtiofs where supported. Apply CNI policy and short-lived workload identities. Pods sharing a sandbox share its kernel. | KVM-capable Linux workers, runtime shim, guest image and guest agent. Reuses cluster APIs but requires compatible storage and networking for each VMM. Fail scheduling if the required runtime class is missing. Apache-2.0, plus the VMM. |
| [libkrun](https://github.com/libkrun/libkrun) and krun | Virtiofs makes OCI roots and selected mounts convenient. The default [TSI](https://github.com/containers/crun/blob/main/krun.1.md) can proxy sockets without a guest NIC. Constrain the VMM network namespace or use passt or TAP. Supply a dedicated guest identity. | Small embedding API, more responsibility for ABI, firmware and images. Linux KVM or entitled Apple silicon process. libkrun and krunvm are Apache-2.0. Check [crun's GPL terms](https://github.com/containers/crun/blob/main/COPYING) for krun. |
| [muvm](https://github.com/AsahiLinux/muvm) | Runs host programs with host filesystem and desktop integration. Supports passt, port forwarding and environment forwarding. Treat accessible user files as exposed. | Useful for Linux compatibility, especially on Asahi. Sharing desktop facilities makes a poor default for hostile code. MIT. |

### Portable and Mac options

For a uniform command line, check that each provider creates the same boundary and implements the requested file and network policies.

| Runtime | Workspace, network and credentials | Prerequisites, benefits and costs |
| --- | --- | --- |
| Docker Sandboxes | Direct mount, private Git clone or no mount. Configure [network rules](https://docs.docker.com/ai-governance/local/network-rules/) and [credential injection](https://docs.docker.com/sandboxes/security/). Audit SSH signing, shared skills, MCP and kit-provided access. | [Supported local hosts](https://docs.docker.com/sandboxes-cli/install/) include Ubuntu 24.04+ with KVM, Apple silicon macOS 14+ and Windows 11 x64 with WHP. Desktop and Engine are optional. [Desktop retired the experimental plugin](https://docs.docker.com/desktop/release-notes/). Prefer `sbx` or a compatible `docker sbx` installation over `docker sandbox`. Convenient kits, vendor account and [plan terms](https://docs.docker.com/subscription-billing/plans/docker-sandboxes/). |
| smolvm | Direct, read-only or [staged directories](https://github.com/smol-machines/smolvm/blob/main/docs/volumes.md). Network is opt-in. Filter hosts and private addresses. [Credential substitution](https://github.com/smol-machines/smolvm/blob/main/docs/credential-substitution.md) keeps selected secrets outside the VM. | Apache-2.0, bundled VMM and kernel. One adapter can cover all three hosts. Test signed Mac releases, Windows image extraction and host-mount semantics. Pin compatible engine and snapshot versions. |
| [Podman Machine](https://docs.podman.io/en/latest/markdown/podman-machine-init.1.html) | Restrict machine shares before adding container binds. Default home sharing can expose credentials. Review user-mode networking, forwarded ports and machine SSH identity. | Apache-2.0. Mature OCI workflow. A separate machine per trust domain costs more than a normal container. Providers and available flags differ by host. |
| Apple frameworks and [container](https://github.com/apple/container) | VZ supplies virtiofs, virtual disks, NAT and socket devices. The CLI exposes [volumes](https://github.com/apple/container/blob/main/docs/volumes.md) and network selection. Provision guest auth separately from registry login. | VZ manages high-level devices. HVF leaves them to the VMM. Native integration needs signed binaries and applicable entitlements. The Apache-2.0 container project targets Apple silicon with macOS 26+. Efficient Linux workloads, limited VM lifecycle control. |
| Tart | Share a named directory with optional `ro`, or transfer a checkout to a private disk. NAT is standard. Softnet can narrow egress. Host-only networking still reaches the host. Disable clipboard, avoid embedded logins and use the guest agent over a local control socket. | Apple silicon, compatible VZ and guest image. Native macOS toolchains and clone reuse justify a larger disk footprint. Check [FSL-1.1-ALv2](https://github.com/cirruslabs/tart/blob/main/LICENSE) and Apple guest terms before distribution or hosting. |
| [Lima](https://lima-vm.io/docs/config/) | Configure only the project share, or disable mounts and copy via SSH. Audit default home mounts, automatic forwarding and host-agent forwarding. Use a dedicated SSH key and egress filter. | Apache-2.0. Readable templates and shell access. Driver-specific mount, forwarding and save behavior prevent treating all instances alike. |
| [OrbStack](https://docs.orbstack.dev/machines/isolated) | Isolated machines omit Mac filesystem integration but retain internet and host management paths. Copy a checkout explicitly. Avoid shared host identities. | Convenient local Linux tooling. Shared kernel rules it out for per-agent hardware isolation. [Commercial use requires licensing](https://docs.orbstack.dev/licensing). |

### Windows and remote execution

Prefer Windows-native WHP where possible. WHP is a hypervisor API. Managing full Hyper-V VMs and configuring a Linux guest inside WSL2 involve separate prerequisites.

| Option | Workspace, network and credentials | Prerequisites, benefits and costs |
| --- | --- | --- |
| [Hyper-V](https://learn.microsoft.com/en-us/virtualization/hyper-v-on-windows/quick-start/enable-hyper-v) | Use a differencing VHDX and guest checkout. Transfer files via SSH or guest services. Use a private switch or firewall-controlled NAT and a guest identity. | Supported Windows edition, SLAT, virtualization enabled and administrative provisioning. Strong Windows-native save controls, larger full guests and host management permissions. Windows and guest licensing apply. |
| [WSL2 and nested KVM](https://learn.microsoft.com/en-us/windows/wsl/wsl-config) | Keep guest disks and sockets on the Linux filesystem. Copy the checkout into the inner VM. Treat Windows interop, drive mounts, localhost forwarding and the outer NAT as separate boundaries. Broker auth at the outer layer. | Verify nested virtualization, Linux CPU flags, KVM module, device permissions and an actual disposable guest. [Reported regressions](https://github.com/microsoft/WSL/issues/41947) show why device presence alone is insufficient. Reuses the Linux adapter at the cost of two kernels and update sensitivity. Windows components plus Linux and VMM licenses. |
| [Windows Sandbox](https://learn.microsoft.com/en-us/windows/security/threat-protection/windows-sandbox/windows-sandbox-configure-using-wsb-file) | Use a read-only mapped folder and a private copy. Disable clipboard and networking in `.wsb`. Keep credentials out of logon commands. | Enable the optional feature on a supported Pro, Enterprise or Education host. Convenient for Windows-only checks, weak fit for durable headless Linux sessions. Windows terms apply. |
| QEMU with WHPX | Use a private qcow2 overlay, SSH transfer and restricted user networking or no NIC. Use guest-only keys. | Install QEMU and enable WHP. Broad guest compatibility, more device emulation and per-host testing. [QEMU licensing](https://www.qemu.org/docs/master/about/license.html) includes GPL components. |
| Remote VMs | Clone a specific revision, stage only required changes and return a patch or artifacts. Restrict provider egress and forward only selected ports. Use expiring repository credentials without personal agent sockets. | Uniform client on all OSes. Account for transfer time, source residency, billing, teardown and provider terms. [Cloud Sandboxes](https://docs.docker.com/sandboxes-cli/cloud/) cannot mount the local workspace. |

The [Sortie plugin](../../plugins/sortie/README.md) already associates sessions with a checkout, launches remote work, follows logs, opens terminals and requests release. Reuse that control surface for remote compute. Distinguish attaching to a live machine, restarting a workload, waking a provider session and restoring guest memory. Expose the provider's actual boundary and charge model before launch. Do not silently redirect an unavailable local job to a remote service.

## Proposed lifecycle

A supervisor on the execution host should own the entire session. TPUI asks for a policy and displays the resolved backend, workspace access, network access, running state and resume level. TPUI delegates persistent local sessions to smolvm. Its one-shot Firecracker invocation uses `--no-api` and its Tart clones are temporary.

### Contract

Treat the execution host as the source of capabilities. A remote daemon cannot rely on a check performed by a desktop client. The current [create-agent path](../../native/tpui/src/state/composer.rs) passes [provider configuration and environment](../../native/tpui/src/protocol.rs). Those fields cannot require a VM. Negotiate a daemon feature before sending a future VM request. Refuse an unsupported request, including on reconnect.

| Operation | Required result | Firecracker on Linux or inside WSL2 | Tart on Apple silicon |
| --- | --- | --- | --- |
| `create(spec)` | A unique handle bound to owner, backend, guest identity, image digest, workspace revision and policy | Allocate a private jail, kernel, per-job writable raw disk and optional TAP. Reserve separate control and vsock sockets. | `tart clone BASE NAME` from a stopped, signed-off local base. Assign a new guest identity before credentials exist. |
| `start(handle)` | A running guest that has completed a versioned handshake | Start the jailed VMM with `--api-sock`. Configure boot source, machine, drives, vsock and optional NIC. Send `InstanceStart`. | Supervise `tart run --no-graphics --no-clipboard --suspendable NAME`. Wait for the guest agent and verify the requested workspace identity. |
| `exec(handle, argv, cwd, grants)` | An execution ID, bounded output streams and a terminal exit status | Connect to a guest listener via the vsock Unix socket. Frame the request and authenticate it. Never expose the VMM API to the guest. | Use [`tart exec`](https://github.com/cirruslabs/tart/blob/main/Sources/tart/Commands/Exec.swift) for the guest runner or bridge a dedicated vsock service. Send argument boundaries intact. |
| `suspend(handle)` | A durable manifest identifying a recoverable generation | Quiesce writes, pause vCPUs, create a snapshot and pair it with immutable copies of all drives. Release the VMM after commit. | `tart suspend NAME` signals the running process. Wait for the state file and suspended VM state. Preserve the VM directory as one generation. |
| `resume(handle, generation)` | The same guest process and working tree, with new network grants | Recreate resources, load into a fresh VMM, resume vCPUs, reconnect the runner and verify the prior execution ID. | `tart run` on the same name with compatible devices restores saved state. Reconnect `tart exec` and verify the runner before accepting input. |
| `destroy(handle)` | Credentials revoked and only the owned resources removed | Stop the process, reap it, release TAP and sockets, then remove owned disk generations when no restore depends on them. | Stop a running clone with `tart stop NAME`. Delete only the owned clone with `tart delete NAME`. Preserve the base. |

Serialize transitions per handle. Keep durable state in a private versioned manifest and publish it atomically after all artifacts are durable. Include an operation ID so recovery can reconcile an interrupted transition against the actual runtime. Do not replay a command after a lost acknowledgment. Return an error and query the execution ID. Keep the draft or transcript recoverable. Require confirmation before discarding saved work.

### Firecracker snapshot protocol

Use the [versioned API definition](https://github.com/firecracker-microvm/firecracker/blob/main/src/firecracker/swagger/firecracker.yaml) matching the installed binary. The controller speaks HTTP over the owner's Unix socket. The payloads below describe one full checkpoint using paths visible inside the jail.

1. Stop accepting work. Ask the guest runner to flush application data, sync storage and retire credentials. Drain acknowledgments before `PATCH /vm` with `{"state":"Paused"}`.
2. Send `PUT /snapshot/create` (CreateSnapshot) with `{"snapshot_type":"Full","snapshot_path":"state","mem_file_path":"ram"}`. Copy or reflink the backing drives at the same paused point. Firecracker does not copy their contents into the RAM file. Preserve the previous generation if any operation fails.
3. Record CPU template and features, host kernel, VMM build, guest architecture, drive paths, lengths, checksums, device identifiers and required external services. Keep the memory file private and immutable. A differential scheme also needs dirty page accounting and the complete ordered base chain.
4. For LoadSnapshot, start a new VMM without booting it. Recreate backing paths, TAP and vsock access. Send `PUT /snapshot/load` with `{"snapshot_path":"state","mem_backend":{"backend_type":"File","backend_path":"ram"},"resume_vm":false}`. Check the response before `PATCH /vm` with `{"state":"Resumed"}`.
5. Reconnect vsock and network sessions, correct the guest clock, rotate grants and verify the in-memory execution ID. Keep the RAM backing file until the restored VMM exits. Demand paging moves some latency to the first command.

Follow [host hardening guidance](https://github.com/firecracker-microvm/firecracker/blob/main/docs/prod-host-setup.md). Separate VMM users, apply jailer, seccomp and cgroup limits, and pin the guest kernel and minimal rootfs by digest. Keep a read-only golden image. Seed a writable block device with the specified Git revision and reviewed changes or stream a bounded archive over vsock. Return a patch for review. Adding virtiofs to this design requires a different VMM or an external file service.

On Windows, run the supervisor, sockets, images and snapshot files inside a dedicated WSL2 distribution. Exchange framed messages with a fixed executable via `wsl.exe --distribution DISTRO --exec ...`. Avoid shell interpolation and arbitrary Windows paths. Recheck nested KVM after host updates. A suspended guest must stay on a compatible host. Switching to Docker after failed restore would start a different job.

### Tart images and saved state

Build separate macOS and arm64 Linux bases. Record the image digest, OS build, configured CPU and RAM, EFI or auxiliary storage, machine identifier and virtual devices. Preinstall a minimal guest runner, tools and the guest agent without login credentials. An APFS clone can share unchanged disk blocks. A downloaded registry image and its unpacked disk still require space.

For fast disposable jobs, a named VirtioFS share is convenient. For durable suspend, prefer a checkout on the guest disk. A live host mount can change underneath suspended processes. Even if the VZ configuration accepts the devices, a RAM snapshot cannot restore the host tree. Test `validateSaveRestoreSupport()` and a real round trip on each guest and host combination before advertising saved-state support. Disable incompatible devices. An unsupported configuration may only offer disk restart.

Tart [persists a generic machine identifier for Linux](https://github.com/cirruslabs/tart/pull/1297). Older guest configurations can lack it. Clone a stopped base first. Never run duplicate saved identities concurrently. Preserve the saved state, configuration and disk together before restoring. Tart consumes the saved state during restore. Keep a recoverable generation until the guest handshake succeeds. A suspended guest can retain tokens even after deletion from the filesystem.

### Credentials, network and rollback

Give each guest a short-lived identity for a narrow host broker. The broker authenticates an execution ID and destination, constrains methods and applies provider credentials outside the guest. Expose only the operations that the job needs. Do not forward a general shell, personal SSH agent, Docker socket, credential directory or unrestricted daemon connection. A broker that injects secrets still lets the guest exercise the granted permissions.

For offline execution, remove or isolate every egress path, including proxy and guest tools. For connected execution, prefer an allowlist enforced outside the guest. Include DNS, IPv6, metadata services, host loopback and private address ranges in tests. A writable repository can compromise a future host build through hooks or scripts. Review diffs before running them. Encrypt snapshots at rest, restrict access to their owner, expire old generations and revoke grants before reuse.

### Latency and disk budget

Budget against working set and storage bandwidth. Neither provider gives a universal end-to-end resume time for an authenticated agent. The following numbers illustrate transfer costs at **1 GiB/s** sustained throughput. They exclude compression, zero-page elision, filesystem cache, fsync, VM initialization, page faults and reconnect time.

| Example | Saved footprint per generation | Illustrative transfer time |
| --- | --- | --- |
| Firecracker with 2 GiB RAM and an 8 GiB writable disk | Plan for a 2 GiB memory file, device state and up to 8 GiB for a full disk copy. Sparse files or reflinks can reduce allocation. | About 2 s for RAM alone or 10 s including a full disk copy. File-backed restore can reach resume before all pages are read. |
| Tart with 8 GiB RAM and a 40 GiB virtual disk | Allow roughly guest RAM for saved state plus VM metadata and allocated changed disk blocks. A full independent copy needs room for the disk too. | About 8 s for an 8 GiB transfer in either direction. Copying 40 GiB of actual disk data adds about 40 s. Measure physical allocation on APFS. |

Measure pause request to durable commit, resume request to runner handshake, and first successful tool operation separately. Record cold and warm p50 and p95, peak host memory, logical size and allocated bytes. Include cleanup time and retained generations. A low pause latency without a durable save is a different result.

## Roadmap and acceptance tests

Keep local execution optional. Promote each capability only after the corresponding host and guest pass the same checks.

| Host | First integration | Durable sessions | Fallback |
| --- | --- | --- | --- |
| Linux | Validate Firecracker cold boots, protected copies, TAP policy and guest output. Add jailer and per-job limits. | Implement the Unix API supervisor and full snapshots before differential saves. Test same-kernel restore first. | Docker Sandboxes or smolvm. Use Cloud Hypervisor when shared filesystem support is essential. |
| macOS | Validate Tart clone, guest agent, share mode and cleanup on Apple silicon. Use Apple container for disposable Linux-only tasks. | Test suspendable macOS and Linux bases separately, first without shares. Keep the VZ configuration and identity stable. | Docker Sandboxes or smolvm. |
| Windows | Validate native Docker Sandboxes with WHP and Windows path handling. Exercise smolvm with private disks for RAM resume. | Add the WSL2 bridge only after proving KVM guest creation and restore. Consider Hyper-V saved state for native Windows tools. | Explicit remote Linux execution through Sortie. |
| All hosts | Compare smolvm against the two native adapters on the same repository, guest task and access policy. | Move supervision to the execution host and negotiate capabilities with TPUI. Offer resume only for tested combinations. | Keep ordinary chat available as a separate user choice. |

For each backend use a disposable checkout with an untracked marker, symlink, spaces and non-ASCII names. Verify protected writes cannot change the host and authorized writes reach only the chosen tree. Check access to a synthetic credential and a listener outside the grant. Exercise launch failure, timeout, client disconnect, full disk, interrupted snapshot and incompatible restore. Confirm no orphaned guests or leaked mounts remain.

For RAM resume, keep a counter and random nonce only in a guest process, plus a separately flushed disk marker. Release the original VMM after saving. Restore and verify the same boot ID, process, nonce, advancing counter and disk marker. Check network reconnection and denial of the expired credential. Test an ordinary restart as a negative control. Repeat after a host reboot and after a kernel update as separate compatibility tests.
