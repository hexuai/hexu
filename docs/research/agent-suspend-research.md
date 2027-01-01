# Suspending agents across a host reboot

2026-12-29. Goal: save running agents+children, reboot into new host kernel, resume same processes (untested w/ hexu). Sources: **Host**=RO dev-host (CachyOS, kernel 7.4.0, `v0.23.0-tp-6`); **Code**=pinned Paseo `6634e555f`; **Pub**=linked docs (unverified).

[Docs](../README.md) · [Recommendation](#recommendation) · [Restart recovery](#restart-recovery-today) · [Options](#options) · [VM limits](#limits-of-any-virtual-machine) · [Test plan](#test-plan)

## Recommendation

Run daemon, agents, repos in 1 KVM VM (hexu-ui remote host); suspend pre-reboot:
1. **libvirt + QEMU** (only candidate documenting restore across host reboots).
2. **smolvm** (1 cmd saves RAM/disks/state without K8s).
3. Skip **Firecracker** (cross-kernel snapshots documented unstable).

Host-resident agents cannot migrate into VM without restarting; use [restart recovery](#restart-recovery-today).

## Restart recovery today

New processes from saved sessions; RAM/commands/terminals lost (Code unless marked):
- `agents.resumeOnStartup`: reopens mid-turn agents, sends resume prompts (4 at a time); queued messages survive.
- Agents awaiting background commands post-turn count as idle (no prompt).
- `hexu stop` records running agents pre-exit. Plain reboots signal daemon systemd scope immediately, SIGKILL @ 10 s (Host); agents exiting pre-record may count as failed & skip resume (unreproduced). Run `hexu stop` from external terminal pre-reboot.

## Options

|Option|RAM save|Cross-kernel|Verdict|
|---|---|---|---|
|[libvirt + QEMU](#libvirt-with-qemu)|Disk|Host reboot doc'd (kernel change unmentioned)|Test 1st|
|[smolvm](#smolvm)|Disk|Unmentioned|Test 2nd|
|[Cloud Hypervisor](#cloud-hypervisor)|Disk|Unmentioned|Fallback (own tooling)|
|[Edera](#edera)|Export|Unmentioned|Poor desktop fit|
|[Firecracker](#firecracker)|Disk|Unstable|No|
|[libkrun / Kata](#libkrun-and-kata-containers)|WIP|Unmentioned|Not yet|
|[CRIU](#criu) / container ckpt|Disk|Unchecked|Blocked (`io_uring`)|
|Hibernation|Disk (restores old kernel)|No|No|
|Cgroup freezer / `SIGSTOP` / suspend-to-RAM|No disk save|No reboot survival|No|

### libvirt with QEMU

`virsh managedsave` saves/stops; next start resumes ([virsh](https://libvirt.org/manpages/virsh.html)). `libvirt-guests` automates on shutdown (`ON_SHUTDOWN=suspend`, `ON_BOOT=start`; `SHUTDOWN_TIMEOUT` shutdown-only; `SYNC_TIME` needs guest agent; [docs](https://libvirt.org/manpages/libvirt-guests.html)). Keep repos on guest disk: virtiofsd <1.11 can't save ([libvirt](https://libvirt.org/kbase/virtiofs)), newer needs identical shared dirs ([virtiofsd](https://docs.rs/crate/virtiofsd/latest/source/doc/migration.md)). Standard machine type: QEMU [`microvm`](https://www.qemu.org/docs/master/system/i386/microvm.html) lacks PCI/ACPI/hotplug & snapshot docs. Host: libvirt 12.10.0, QEMU 11.2.0 installed; `libvirt-guests` disabled; no guest defined.

### smolvm

`smolvm machine pause`/`resume` saves/restores RAM, disks, state (failed resume keeps state; needs `--branchable`; [pause-resume](https://github.com/smol-machines/smolvm/blob/main/docs/pause-resume.md)). Notes "host, CPU and device compatibility restrictions" (reboots/kernels unmentioned). Linux KVM, Apple Silicon, Windows; Apache-2.0; v1.46.3 (2026-12-29; [README](https://github.com/smol-machines/smolvm)). [Arch repo](https://github.com/smol-machines/smolvm/blob/main/docs/install-arch.md) sets `SigLevel = Optional TrustAll` (unsigned), AUR lacks snapshots; test pinned release + SHA-256.

### Cloud Hypervisor

Pauses, saves config/RAM/devices to dir, restores paused; guest clock advances by suspended time by default ([snapshot_restore](https://github.com/cloud-hypervisor/cloud-hypervisor/blob/main/docs/snapshot_restore.md)). Host kernels, compat, virtiofs unmentioned; needs custom images, net, lifecycle services.

### Edera

Pub: v1.14 (2026-12-04) suspends/resumes KVM/Xen PV zones (disk persistence unstated; [notes](https://docs.edera.dev/reference/release-notes/v1.14.0/)). `protect zone export` dumps RAM/CPU/devices/workloads, rejects host mounts/passthrough, assigns new ID+default-net IP on import ([CLI](https://docs.edera.dev/reference/cli/v1.14.0/)). Defaults to Xen (host boots Edera kernel); KVM Early Access/non-prod ([installer](https://docs.edera.dev/guides/install/edera-installer/)). [No-K8s](https://docs.edera.dev/guides/standalone/no-kubernetes/) uses AWS image, needs registry key, no pricing/Arch info. More host changes/deps than libvirt.

### Firecracker

Cross-kernel loads unstable (KVM state semantics may change; only 5.10→6.1 on 3 server types listed w/o guarantee; [versioning](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/versioning.md)). Open vsock closes; net may drop ([snapshots](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/snapshot-support.md)).

### libkrun and Kata Containers

Open: [libkrun #748](https://github.com/libkrun/libkrun/issues/748) (June 2026: macOS only), [Kata #13653](https://github.com/kata-containers/kata-containers/issues/13653). smolvm ships snapshot-enabled libkrun fork.

### CRIU

Daemon worker holds `io_uring` (Host), unsupported by CRIU (open request [#2131](https://github.com/checkpoint-restore/criu/issues/2131); 2021 [PR #1597](https://github.com/checkpoint-restore/criu/pull/1597) closed unmerged), also blocking container checkpoints. Checkpointing agents alone severs pipes, breaks boot-ID/start-time tracking. Host Claude/Codex/OpenCode held no `io_uring` (other obstacles untested).

## Limits of any virtual machine

Provider connections drop (waiting agents retry/fail; local cmds continue); clock timeouts/schedules can fire, tokens can expire; whole-VM suspend (separate suspension needs 1 VM/agent group); guest kernel updates still need guest reboot; RAM images hold creds (require private perms, disk encryption, post-use deletion); no direct host file/GPU/desktop access.

## Test plan

New VM + isolated `PASEO_HOME` (never touch port 6767):
1. Start 1 Claude + 1 Codex mid-turn, counter shell, build, terminal; record PIDs, guest boot ID, counter.
2. Suspend/resume w/o host reboot: PIDs & boot ID unchanged, counter gap-free.
3. hexu-ui reconnects, agents finish/recover on new message, 0 dup messages/commands.
4. Repeat across same-kernel & new-kernel host reboots; record image size, save/resume times, clock drift.
5. Reject if step 4 fails or failed resume loses saved state.

## Possible hexu features

- **`hexu reboot`:** list affected commands/terminals/agents, confirm, stop daemon cleanly, reboot (no VM).
- **Safe plain reboot:** record running agents before systemd signals them.
- **Suspendable host:** hexu-ui-managed VM daemon suspend/resume (only if test plan passes).
