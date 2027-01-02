# Agent isolation with microVMs

Checked 2026-12-30. Use **Firecracker** (Linux) and **Tart** (Apple silicon) when hexu must own guest, disks, and resumable session. Start with **Docker Sandboxes** on Windows; keep WSL2+Firecracker where nested KVM passes.

For **one CLI + RAM resume across 3 OSes**, evaluate [smolvm](https://github.com/smol-machines/smolvm) first (Linux guest on Windows). [Docker Sandboxes](https://docs.docker.com/sandboxes-cli/) packages more tooling/auth; only cloud preserves processes across stop. Remote Linux hides host diffs when off-machine checkouts are acceptable.

[Docs](../README.md) · [Try a job](#shipped-in-hexu-ui) · [Comparison](#cross-os-abstraction-and-suspend-support) · [Lifecycle](#proposed-lifecycle) · [Roadmap](#roadmap-and-acceptance-tests)

## Shipped in hexu-ui

hexu-ui runs smolvm directly on Linux/macOS/Windows: non-interactive guest cmd/prompt in local workspace, one-shot or [persistent](#keep-a-smolvm-machine).

1. Pick disposable, secret-free workspace first.
2. **Settings → Experimental** (Experimental level): enable **Run agents in microVMs**, follow [setup checks](#set-up-smolvm).
3. **Workspace**: **Protect host** (RO share) or **Read-write** (edits host). Both mount `/workspace`, expose hidden files, Git metadata, project config.
4. **Network**: **Offline** or **Allow** (blocks private addrs; agents can still read hidden files like `.env` and send contents over net). Host image pulls and diagnostics can still use net.
5. Use [default OpenCode image](#choose-an-image) or trusted custom image + JSON-array guest cmd (exe, args, any end-of-options); hexu-ui appends prompt as 1 arg.
6. **Test run** (Settings): checks default image in empty temp project (`opencode --version`, **Protect host**, guest net off).
7. [Log in inside persistent machine](#log-in-inside-the-machine) for provider. **New agent → New microVM agent → Run in microVM**.

Text-only panel, separate draft (ordinary chat uses daemon); shows output tail on exit, keeps draft on failure, close clears in-memory result; 30-min job limit; keep hexu-ui open, check leftover VMs post-interrupt/timeout. Composer control shows workspace machine state when MicroVM agents enabled or persistent machine running/suspended (click/right-click/Shift+F10 focused to manage/open page; net/workspace/resource choices set new-machine defaults). Launcher inherits only OS profile, search path, runtime-dir, temp-dir vars; review runtime's own profile/integrations pre-run.

### Set up smolvm

**System checks** reports binary, runtime health, HW virt, hypervisor access separately (**Missing**=absent, **Failed**=problem, **Unknown**=insufficient evidence). Runtime needs smolvm ≥1.39.0, `smolvm machine ls` OK, resource-limit support; pass verifies prerequisite only.

1. Review cmd: [Arch/CachyOS `extra`](https://archlinux.org/packages/extra/x86_64/smolvm/) (`sudo pacman -S smolvm`), Apple silicon [Homebrew](https://github.com/smol-machines/homebrew-tap) (`brew install smol-machines/tap/smolvm`), other supported Linux/Win x64 [pinned release](https://github.com/smol-machines/smolvm/releases/tag/v1.46.5) + SHA-256 pre-extract.
2. **Install**+confirm (local hexu-ui terminal; enter sudo password there) or **Copy**.
3. Auto-rechecks on exit, returns to checks on success if viewing terminal. On fail: **View install terminal → Retry**. Use **Recheck** after manual firmware/hypervisor/perm edits.

Linux: KVM + RW `/dev/kvm` (new login session post-group change). macOS: Hypervisor.framework + binary entitlement. Windows: WHP enabled + hypervisor running. Manager `manager_microvm_action` inspect returns `data.setup.checks` + `data.setup.install` (shell+cmd when available).

### Choose an image

**Default image**: official OpenCode 2.7.0 ([MIT](https://github.com/anomalyco/opencode/blob/v2.7.0/LICENSE)); Settings & panel show full source pre-launch:

```text
ghcr.io/anomalyco/opencode:2.7.0@sha256:eec89022e4457f0d8039f279ac30a12724c705a78f5d24ed57cbca2db0d7739c
```

OCI index: Linux amd64 (141,498,962 B) & arm64 (140,180,886 B) compressed. **Check for newer OpenCode** finds stable release; verify tag+digest in [OpenCode registry package](https://github.com/anomalyco/opencode/pkgs/container/opencode), enter pinned ref in **Image**; **Reset to default** restores bundled ref.

smolvm uses explicit cmd for one-shot + persistent exec; hexu-ui passes `opencode run -- <prompt>` as separate args (OCI entrypoint if no explicit workload). New persistent default machine runs idle process for exec/interactive login. Alpine 3.25.1 + musl (**glibc-only programs fail**; use trusted glibc image if needed). Lacks Git, curl, system ripgrep (shell cmds/hooks calling them fail; no Git diff/clone/commit or OpenCode Git worktree mode).

### Build an image with tools

[Optional Dockerfile](https://github.com/hexuai/hexu-ui/blob/main/microvm/Dockerfile) adds Git, curl, ripgrep, CA certs, Bash to pinned image. Build where GHCR+Alpine reachable; transfer archive if smolvm can't pull. From repo root:

```sh
docker build -t hexu-ui-opencode:2.7.0-tools - < ../hexu-ui/microvm/Dockerfile
docker save -o hexu-ui-opencode-tools.tar hexu-ui-opencode:2.7.0-tools
```

Match host arch; put abs path in **Image**, keep OpenCode guest cmd; no creds in image. Existing persistent machine: follow [machine controls](#keep-a-smolvm-machine) first.

### Log in inside the machine

Persistent machine + **Allow** net:
1. **New microVM agent → Persistent → Create and start**; copy machine name once **Running**.
2. Local terminal (replace `MACHINE` with copied name): `smolvm machine exec --name MACHINE -it -- opencode auth login`.
3. Enter creds in provider flow only (keep host logins/API keys out of image, shared workspace, args).
4. Run tasks there (one-shot has fresh storage; destroy deletes guest creds).

### Set smolvm limits

**Settings → Experimental → Default session** (**One-shot**/**Persistent**); sliders/resets under **Size of new machines**; binary units (1 GB=1024 MiB).

|Setting|Default|hexu-ui range|Flag|
|---|---|---|---|
|CPUs|2|1-16 vCPUs|`--cpus`|
|Memory|2 GB|0.5-32 GB|`--mem`|
|Disk|10 GB|1-128 GB|`--storage`|

Passed to `machine run`/`machine create`. **Disk**=image layers+guest data (excl. shared host writes/RAM snapshots). Persistent status shows limits; default edits leave existing machines unchanged.

### Keep a smolvm machine

**New microVM agent → Persistent** (needs `machine create --label`, `machine ls --json`); 1/canonical folder; survives panel/hexu-ui close.
1. **Create and start** (verify custom image default workload safe; verifies folder records via `smolvm machine ls --json` & attaches).
2. **Running → Run in microVM** (`machine exec` in `/workspace`; guest files/procs persist; harness owns history).
3. **Suspend**→**Suspended**; **Resume** restores RAM; **Stopped → Start** (disk boot, no RAM).
4. **Destroy → Destroy machine** deletes guest disks/RAM, keeps host edits.

Probes [RAM pause/resume](https://github.com/smol-machines/smolvm/blob/main/docs/pause-resume.md), starts compatible `--branchable`; **Suspend**=`machine pause`. Host-backed layers (unpacked root dirs) block capture (use archive). Saved RAM holds secrets; shared folder can drift while suspended. Post-interrupt/external edit: **Check again** beside status; checks label/mount/net pre-op (+limits on interrupted-create adopt); gone machine clears record; changed image/access needs restore/destroy, never revokes running access; failed resume never boots fresh.

### Control MicroVMs from Manager

[Manager MicroVM action](../../plugins/manager/README.md#microvms) shares diagnostics, installer, settings, persistent workspace records; see ref for preview, confirm, inventory, task monitoring.

## Cross-OS abstraction and suspend support

**Live pause**: halted, RAM in host. **Saved machine**: restores procs from RAM+devices+matching disks. **Disk persistence**: fresh boot. RAM snapshots can't roll back shared host dirs, ext services, expired creds. Host upgrades: [agent suspension](agent-suspend-research.md). Boot figures=upstream claims (differing endpoints/caches, not hexu-ui benches); "Measure"=no comparable guarantee; cold launch includes pull, provision, transfer, readiness, sign-in.

|Option|Isolation boundary|Suspend, resume & snapshots|Boot evidence / main cost|
|---|---|---|---|
|[Firecracker](https://firecracker-microvm.github.io/)|Linux KVM, kernel/VMM (WSL2 nested KVM); low abstraction.|[Pause, full/diff RAM](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/snapshot-support.md); disks separate.|<125 ms minimal; copies/agent add time.|
|[Tart](https://tart.run/quick-start/)|Apple VZ/clone (macOS/Linux); Apple silicon only.|[Suspendable](https://github.com/cirruslabs/tart/blob/main/Sources/tart/Commands/Run.swift); [2.42](https://github.com/cirruslabs/tart/releases/tag/2.42.0) Linux stable ID.|Measure clone/boot/handshake; multi-GiB bases.|
|[smolvm](https://github.com/smol-machines/smolvm)|CLI/API (KVM, HVF, Win x64 WHP); kernel/machine.|[Branchable](https://github.com/smol-machines/smolvm/blob/main/docs/pause-resume.md) RAM/disk; [Windows](https://github.com/smol-machines/smolvm/blob/main/docs/limitations.md) pause/resume. Live branching freezes source; active virtiofs DAX can block capture.|Subsecond; measure unpack/mount.|
|[Docker Sandboxes](https://docs.docker.com/sandboxes/architecture/)|Desktop CLI; microVM/sandbox (Linux kernel+Engine).|[Local stop](https://docs.docker.com/sandboxes/lifecycle/): files; templates: images. [Cloud stop](https://docs.docker.com/reference/cli/sbx/stop/): RAM/disk same ID (lifetime/host-failure limits).|Measure kit pull vs restart; attach skips boot.|
|[Edera Protect](https://docs.edera.dev/technical-overview/architecture/overview/)|Cluster API; Xen-derived type-1 (Linux); kernel/zone.|[1.13](https://docs.edera.dev/reference/cli/v1.13.0/): suspend/resume, gated export/import (RAM/vCPUs/devices).|Measure zone vs node/pull.|
|[Cloud Hypervisor](https://www.cloudhypervisor.org/)|Linux VMM (KVM/MSHV); no native Win.|[Pause/snapshot/restore](https://github.com/cloud-hypervisor/cloud-hypervisor/blob/main/docs/snapshot_restore.md) (RAM+devices); validate ext devices.|<100 ms userspace (direct kernel).|
|[libkrun](https://github.com/libkrun/libkrun), [krun](https://github.com/containers/crun/blob/main/krun.1.md), [krunvm](https://github.com/libkrun/krunvm)|KVM/HVF (WHP evolving); krun=OCI, krunvm=Buildah.|No uniform resume; [issue #748](https://github.com/libkrun/libkrun/issues/748).|Measure init/image prep.|
|[muvm](https://github.com/AsahiLinux/muvm)|Linux desktop via libkrun; shared guest.|Live reuse only.|Measure boot vs dispatch.|
|[Podman Machine](https://docs.podman.io/en/latest/markdown/podman-machine.1.html)|QEMU/VZ/WSL2/Hyper-V; shared kernel.|Disk only; no portable RAM save.|Measure provision vs warm container.|
|[Kata Containers](https://github.com/kata-containers/kata-containers/blob/main/docs/hypervisors.md)|OCI/K8s Linux; VM/pod (QEMU/CH/Firecracker).|Snapshot misses pod/volumes/net; [issue #13754](https://github.com/kata-containers/kata-containers/issues/13754).|Measure shim, agent, volumes, CNI.|
|[Virtualization.framework](https://developer.apple.com/videos/play/wwdc2023/10007/) / [apple/container](https://github.com/apple/container)|Mac framework or Linux VM/container (Apple silicon).|VZ: device-dependent; container: no RAM API.|[Containerization](https://github.com/apple/containerization): subsecond (tuned kernel).|
|[Lima](https://lima-vm.io/docs/config/vmtype/)|QEMU (Linux), VZ/QEMU (Mac), WSL2 (Win); dedicated instance.|[Snapshots](https://lima-vm.io/docs/config/snapshots/): RAM only on running mountless QEMU.|Measure setup, cloud-init, SSH.|
|[OrbStack](https://docs.orbstack.dev/machines/isolated)|Mac only; shared kernel in outer VM ([arch](https://docs.orbstack.dev/architecture)).|Disk/idle mgmt; no RAM guarantee.|Measure outer VM vs dispatch.|
|[Hyper-V](https://learn.microsoft.com/en-us/virtualization/hyper-v-on-windows/user-guide/checkpoints)|Win-only; full VM/agent.|Standard/save: RAM; production: fresh boot.|Measure boot/restore+reconnect.|
|[WSL2](https://learn.microsoft.com/en-us/windows/wsl/wsl2-faq)|Shared utility VM; add nested Firecracker.|Export/import: files; nested VMM: RAM.|WSL cold start + inner VM.|
|[Windows Sandbox](https://learn.microsoft.com/en-us/windows/security/application-security/application-isolation/windows-sandbox/)|Disposable Win guest; no Linux parity.|Close discards; restart ≠ RAM.|Measure launch+bootstrap.|
|[QEMU](https://www.qemu.org/docs/master/system/images.html)|KVM/HVF/[WHPX](https://www.qemu.org/docs/master/system/whpx.html); devices/accel vary.|`savevm`/`loadvm` if matching; verify WHPX.|Measure firmware, boot, service.|
|[Sortie](https://github.com/maci0/hexu-plugin-sortie)|Remote controls; VM/container/SSH per provider.|`pause`/`resume` may target turn/pod.|Measure queue, provision, SSH, transfer.|

## Operational tradeoffs

VMs shield host kernels from guest syscalls; mounts, bridges, forwarded sockets, host helpers widen reach. Licenses cover runtimes only (guest OS/firmware/images/services separate).

### Linux and cluster runtimes

Small VMM when owning guest; orchestrator when scheduling/image policy/pod storage exist.

|Runtime|Workspace, net & creds|Prereqs, tradeoffs & license|
|---|---|---|
|[Firecracker](https://github.com/firecracker-microvm/firecracker)|Block, guest checkout, or bounded [vsock](https://github.com/firecracker-microvm/firecracker/blob/main/docs/vsock.md) (no stock virtiofs). No NIC or TAP+routing+token proxy.|Linux x86-64/arm64+KVM. Tiny surface, explicit snapshots; own kernel/rootfs/jailer/net/supervisor. Apache-2.0.|
|[Cloud Hypervisor](https://github.com/cloud-hypervisor/cloud-hypervisor)|Block/virtiofsd, TAP, vsock, scoped broker. Check ext fs daemon pre-live-share restore.|More devices/hotplug; pick when virtiofs > minimal surface. [Apache/BSD](https://github.com/cloud-hypervisor/cloud-hypervisor/tree/main/LICENSES).|
|[Edera](https://docs.edera.dev/support/faq/)|Pod volumes/net policy; restrict SA, block metadata, filter egress. [Zone](https://docs.edera.dev/technical-overview/security/security-model/) trusts creating spec.|Supported Linux+hypervisor control plane. PV works w/o HW virt; fleet mgmt + vendor/snapshot licensing vs Xen.|
|[Kata](https://github.com/kata-containers/kata-containers)|containerd/CRI-O runtime class; CSI block/virtiofs, CNI, short-lived IDs. Shared sandbox=shared kernel.|KVM Linux workers, shim, guest image/agent; fail scheduling if class missing. Check storage/net per VMM. Apache-2.0+VMM.|
|[libkrun](https://github.com/libkrun/libkrun) / krun|Virtiofs for OCI roots/mounts. [TSI](https://github.com/containers/crun/blob/main/krun.1.md) proxies sockets NIC-less; constrain netns or passt/TAP + guest ID.|Small embed API; own ABI/firmware/images. KVM or entitled Apple silicon. Apache-2.0; krun [GPL](https://github.com/containers/crun/blob/main/COPYING).|
|[muvm](https://github.com/AsahiLinux/muvm)|Host binaries/fs/desktop, passt, port/env fwd; user files exposed.|Linux compat (Asahi); poor default for hostile code. MIT.|

### Portable and Mac options

Verify equivalent boundary + file/net policy enforcement per provider.

|Runtime|Workspace, net & creds|Prereqs, tradeoffs & license|
|---|---|---|
|Docker Sandboxes|Mount, private clone, or none. [Net rules](https://docs.docker.com/ai-governance/local/network-rules/), [cred injection](https://docs.docker.com/sandboxes/security/); audit SSH signing/skills/MCP/kits.|[Hosts](https://docs.docker.com/sandboxes-cli/install/): Ubuntu 24.04+ KVM, macOS 14+ Apple silicon, Win 11 x64 WHP. Desktop optional ([plugin retired](https://docs.docker.com/desktop/release-notes/)). Use `sbx`/`docker sbx` (not `docker sandbox`). Account+[plan terms](https://docs.docker.com/subscription-billing/plans/docker-sandboxes/).|
|smolvm|Direct, `:ro`, or [staged dirs](https://github.com/smol-machines/smolvm/blob/main/docs/volumes.md). Opt-in filtered net; [cred substitution](https://github.com/smol-machines/smolvm/blob/main/docs/credential-substitution.md) outside VM.|Apache-2.0; bundled VMM/kernel across 3 OSes. Test signed Mac, Win extraction, mount semantics; pin versions.|
|[Podman Machine](https://docs.podman.io/en/latest/markdown/podman-machine-init.1.html)|Limit shares pre-container binds (default home exposes creds); audit user-mode net, ports, SSH ID.|Apache-2.0; mature OCI. Heavier than container; flags vary by host.|
|Apple VZ / [container](https://github.com/apple/container)|VZ: virtiofs, disks, NAT, sockets. CLI: [volumes](https://github.com/apple/container/blob/main/docs/volumes.md)+net. Separate guest auth from registry login.|VZ owns high-level devices (HVF leaves to VMM); signed/entitled. container (Apache-2.0): Apple silicon, macOS 26+; limited lifecycle.|
|Tart|Named share (opt. `ro`) or disk copy. NAT/Softnet; host-only reaches host. No clipboard/embedded logins; guest agent on local socket.|Apple silicon, VZ, image. macOS toolchains/clones justify size. Check [FSL-1.1-ALv2](https://github.com/cirruslabs/tart/blob/main/LICENSE)+Apple terms.|
|[Lima](https://lima-vm.io/docs/config/)|Project mount only or SSH copy. Audit home mounts, auto/host-agent fwd. Dedicated SSH key+egress filter.|Apache-2.0; readable templates. Driver diffs prevent equivalence.|
|[OrbStack](https://docs.orbstack.dev/machines/isolated)|Drops Mac fs, keeps internet/host mgmt. Copy checkout explicitly; no shared host IDs.|Good local Linux; shared kernel ≠ HW isolation. [Commercial](https://docs.orbstack.dev/licensing).|

### Windows and remote execution

Prefer Windows-native WHP (API); full Hyper-V VMs and WSL2 Linux have separate prereqs.

|Option|Workspace, net & creds|Prereqs, tradeoffs & license|
|---|---|---|
|[Hyper-V](https://learn.microsoft.com/en-us/virtualization/hyper-v-on-windows/quick-start/enable-hyper-v)|Diff VHDX+guest checkout; SSH/guest-services; private switch or firewalled NAT; guest ID.|Supported Win, SLAT, virt, admin setup. Strong save controls; heavy. Win/guest licensing.|
|[WSL2 + nested KVM](https://learn.microsoft.com/en-us/windows/wsl/wsl-config)|Disks/sockets on Linux fs; copy checkout in. Isolate interop, drive mounts, localhost, outer NAT; broker auth outside.|Verify nested virt, CPU flags, KVM, perms, live guest ([regressions](https://github.com/microsoft/WSL/issues/41947)). Two kernels, update-sensitive. Win+Linux/VMM licenses.|
|[Windows Sandbox](https://learn.microsoft.com/en-us/windows/security/threat-protection/windows-sandbox/windows-sandbox-configure-using-wsb-file)|RO mapped folder+copy; disable clipboard/net in `.wsb`; no logon creds.|Pro/Enterprise/Education feature. Weak for durable headless Linux. Win terms.|
|QEMU + WHPX|qcow2 overlay, SSH, restricted user net/no NIC, guest keys.|QEMU+WHP. Broad compat, heavier emulation, per-host testing. [GPL components](https://www.qemu.org/docs/master/about/license.html).|
|Remote VMs|Clone rev, stage diffs, return patch/artifacts. Restrict egress, selected ports, expiring repo creds (no agent sockets).|Uniform client; budget transfer, residency, billing, teardown, terms. [Cloud Sandboxes](https://docs.docker.com/sandboxes-cli/cloud/) lack local mounts.|

Reuse [Sortie](https://github.com/maci0/hexu-plugin-sortie) (checkouts, launch, logs, terminals, release) for remote compute. Distinguish attach, restart, wake, RAM restore; show boundary/cost upfront; never silently redirect local jobs to remote.

## Proposed lifecycle

Execution-host supervisor should own session; client displays runtime, workspace access, net access, running state, available resume mode.

### Contract

Execution host is capability authority (remote daemons can't trust desktop checks). Current [create-agent path](https://github.com/hexuai/hexu-ui/blob/main/src/state/composer.rs) passes [provider config/env](https://github.com/hexuai/hexu-ui/blob/main/src/protocol.rs) (can't require VMs). Negotiate daemon feature pre-VM requests; refuse unsupported ones incl. on reconnect.

|Operation|Required result|Firecracker (Linux/WSL2)|Tart (Apple silicon)|
|---|---|---|---|
|`create(spec)`|Handle: owner, backend, guest ID, digest, rev, policy|Jail, kernel, writable raw disk, opt. TAP, control/vsock sockets.|`tart clone BASE NAME` (stopped signed-off base); new ID pre-creds.|
|`start(handle)`|Running guest+versioned handshake|Jailed `--api-sock`; boot, machine, drives, vsock, opt. NIC; `InstanceStart`.|`tart run --no-graphics --no-clipboard --suspendable NAME`; verify agent/workspace ID.|
|`exec(handle, argv, cwd, grants)`|Exec ID, bounded streams, exit status|vsock Unix listener; frame+auth (no VMM API).|[`tart exec`](https://github.com/cirruslabs/tart/blob/main/Sources/tart/Commands/Exec.swift) or vsock bridge; preserve argv.|
|`suspend(handle)`|Durable generation manifest|Quiesce, pause, snapshot+immutable drives; release VMM post-commit.|`tart suspend NAME`; await state; keep VM dir as generation.|
|`resume(handle, generation)`|Same proc/tree+fresh grants|Recreate, load, resume, reconnect, verify exec ID.|`tart run` same name/devices; reconnect `tart exec`, verify runner.|
|`destroy(handle)`|Revoked creds; owned resources removed|Stop/reap, free TAP/sockets, delete unreferenced disks.|`tart stop NAME`+`tart delete NAME` (clone only; keep base).|

Serialize per handle. Store durable state in private versioned manifest written atomically after artifacts are durable, w/ op ID for recovery. Never replay lost acks; return error and query exec ID. Keep drafts recoverable; confirm pre-discard.

### Firecracker snapshot protocol

Match [API definition](https://github.com/firecracker-microvm/firecracker/blob/main/src/firecracker/swagger/firecracker.yaml) to binary. HTTP over owner's Unix socket; paths inside jail.
1. Stop work; runner flushes, syncs, retires creds. Drain → `PATCH /vm` `{"state":"Paused"}`.
2. `PUT /snapshot/create` (`CreateSnapshot`): `{"snapshot_type":"Full","snapshot_path":"state","mem_file_path":"ram"}`. Copy/reflink drives at pause (excluded from RAM); keep prior generation on fail.
3. Record CPU template/features, host kernel, VMM build, arch, drive paths/lengths/checksums, device IDs, ext services. RAM private/immutable. Diff saves add dirty-page tracking + ordered base chain.
4. `LoadSnapshot`: start unbooted VMM, recreate paths/TAP/vsock, send `PUT /snapshot/load` `{"snapshot_path":"state","mem_backend":{"backend_type":"File","backend_path":"ram"},"resume_vm":false}`; on success, `PATCH /vm` `{"state":"Resumed"}`.
5. Reconnect vsock/net, fix clock, rotate grants, verify exec ID. Keep RAM file until exit; demand paging shifts latency to 1st cmd.

[Hardening](https://github.com/firecracker-microvm/firecracker/blob/main/docs/prod-host-setup.md): separate users, jailer, seccomp, cgroups, pinned kernel/rootfs, RO golden image. Seed writable block (rev+reviewed changes or vsock archive); return patch. Virtiofs needs another VMM/ext fs.

Windows: supervisor/sockets/images/snapshots in dedicated WSL2 distro via `wsl.exe --distribution DISTRO --exec ...` (no shell interpolation/arbitrary Win paths). Recheck nested KVM post-update. Pin suspended guests to compatible hosts; never swap to Docker on failed restore.

### Tart images and saved state

Separate macOS & arm64 Linux bases recording digest, OS build, CPU/RAM, EFI/aux, machine ID, devices; minimal runner/tools/agent, no logins. APFS clones share unchanged blocks (downloads+unpacked disks still use space). VirtioFS shares suit disposable jobs; use guest disk for durable suspend (host mounts drift; RAM ignores them). Run `validateSaveRestoreSupport()` + real round trip per pair; disable incompatible devices or offer disk restart only. Tart [persists Linux machine ID](https://github.com/cirruslabs/tart/pull/1297) (older configs may lack it). Clone stopped base; never run duplicate saved IDs concurrently. Keep state/config/disk together (restore consumes state); hold backup generation until handshake succeeds. Suspended guests can retain deleted tokens.

### Credentials, network and rollback

Short-lived guest ID → narrow host broker (validates exec ID, dest, methods; injects creds outside guest). Never forward shell, SSH agent, Docker socket, cred dir, unrestricted daemon; injection still grants allowed perms. Offline: isolate all egress (proxies/tools). Connected: external allowlist; test DNS, IPv6, metadata, loopback, private ranges. Review diffs pre-host-builds (repo hooks/scripts). Encrypt snapshots at rest, owner-only, expire old generations, revoke grants pre-reuse.

### Latency and disk budget

Driven by working set+storage bandwidth (no universal agent resume time). Estimates @ **1 GiB/s** sustained (excl. compression, zero-page elision, cache, fsync, init, page faults, reconnect):

|Example|Footprint/generation|Illustrative transfer|
|---|---|---|
|Firecracker (2 GiB RAM, 8 GiB disk)|2 GiB RAM+device state+≤8 GiB disk copy (sparse/reflink cuts alloc).|~2 s RAM, ~10 s w/ full disk. File-backed restore can resume before all pages read.|
|Tart (8 GiB RAM, 40 GiB disk)|~RAM saved state+metadata+changed blocks (full copy adds disk).|~8 s / 8 GiB; 40 GiB copy adds ~40 s. Measure APFS alloc.|

Measure pause→commit, resume→handshake, 1st tool call: cold/warm p50/p95, peak host RAM, logical vs allocated bytes, cleanup, retained generations. Fast pause ≠ durable save.

## Roadmap and acceptance tests

Keep local execution optional; promote each capability only after host/guest passes same checks.

|Host|First integration|Durable sessions|Fallback|
|---|---|---|---|
|Linux|Firecracker cold boots, protected copies, TAP, guest output; add jailer+limits.|Unix API supervisor+full snapshots before diff; same-kernel first.|Docker Sandboxes/smolvm (CH if shared fs).|
|macOS|Tart clone, agent, share, cleanup (Apple silicon); Apple container for Linux.|Suspendable macOS/Linux bases mountless; stable VZ config/ID.|Docker Sandboxes/smolvm.|
|Windows|Native Docker Sandboxes (WHP)+paths; smolvm private disks for RAM resume.|WSL2 bridge after proving KVM create/restore; Hyper-V for Win tools.|Explicit remote Linux (Sortie).|
|All hosts|Compare smolvm vs native adapters (same repo, task, policy).|Host supervisor+hexu-ui capability negotiation; resume tested combos only.|Ordinary chat (user choice).|

Test each backend: disposable checkout (untracked marker, symlink, spaces, non-ASCII). Verify protected writes blocked, authorized writes scoped, synthetic creds/outside listeners denied. Test launch fail, timeout, disconnect, full disk, interrupted snapshot, incompatible restore; zero orphans/leaked mounts.

RAM resume: counter+random nonce in guest proc only+flushed disk marker. Release VMM post-save; restore, verify boot ID, proc, nonce, advancing counter, disk marker, reconnect, expired-cred denial. Negative control: restart. Re-test post-reboot & kernel update.
