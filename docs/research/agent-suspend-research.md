# Suspending agents across a host reboot

Checked 2026-12-29. Goal: save running agents + child processes, reboot into a new host kernel, resume same processes (untested with TurboPaseo). Sources: **Host** = read-only checks on the dev host (CachyOS, kernel 7.4.0, `v0.23.0-tp-6`); **Code** = pinned Paseo `6634e555f`; **Published** = linked docs (unverified).

[All documentation](../README.md) · [Recommendation](#recommendation) · [Restart recovery](#restart-recovery-today) · [Options](#options) · [VM limits](#limits-of-any-virtual-machine) · [Test plan](#test-plan)

## Recommendation

Run daemon, agents, and repos in 1 KVM VM (connected from TPUI as a remote host) and suspend before reboot:
1. **libvirt + QEMU** first (only candidate documenting restore across host reboots).
2. **smolvm** second (single command saves RAM/disks/state without Kubernetes).
3. Skip **Firecracker** (documents cross-kernel snapshot loads as unstable).

Host-resident agents cannot migrate into a VM without restarting; use [restart recovery](#restart-recovery-today).

## Restart recovery today

Restarts new processes from saved sessions; RAM, running commands, terminals are lost (code, unless marked):
- `agents.resumeOnStartup` reopens mid-turn agents and sends resume prompts (4 at a time); queued messages survive.
- Agents awaiting background commands after ending a turn count as idle (no prompt).
- `tp stop` records running agents before exit. Plain reboots signal the daemon's systemd scope at once and SIGKILL after 10 s (host); agents exiting before recording may count as failed and skip resume (unreproduced). Run `tp stop` from an external terminal before rebooting.

## Options

- **[libvirt with QEMU](#libvirt-with-qemu):** RAM to disk; host reboot documented (kernel change unmentioned). Test first.
- **[smolvm](#smolvm):** RAM to disk; cross-kernel unmentioned. Test second.
- **[Cloud Hypervisor](#cloud-hypervisor):** RAM to disk; cross-kernel unmentioned. Fallback (own tooling).
- **[Edera](#edera):** RAM via export; cross-kernel unmentioned. Poor desktop fit.
- **[Firecracker](#firecracker):** RAM to disk; cross-kernel unstable. No.
- **[libkrun and Kata Containers](#libkrun-and-kata-containers):** RAM save WIP; cross-kernel unmentioned. Not yet.
- **[CRIU](#criu) / container checkpoint:** RAM to disk; unchecked. Blocked by `io_uring`.
- **Hibernation:** restores old kernel. No. **Cgroup freezer / `SIGSTOP` / suspend-to-RAM:** no disk save or reboot survival. No.

### libvirt with QEMU

`virsh managedsave` saves/stops a guest; next start resumes ([virsh](https://libvirt.org/manpages/virsh.html)). `libvirt-guests` automates on shutdown (`ON_SHUTDOWN=suspend`, `ON_BOOT=start`; `SHUTDOWN_TIMEOUT` is shutdown-only; `SYNC_TIME` needs guest agent; [libvirt-guests](https://libvirt.org/manpages/libvirt-guests.html)). Keep repos on guest disk: virtiofsd <1.11 cannot save ([libvirt](https://libvirt.org/kbase/virtiofs)), newer needs identical shared dirs ([virtiofsd](https://docs.rs/crate/virtiofsd/latest/source/doc/migration.md)). Use standard machine type: QEMU [`microvm`](https://www.qemu.org/docs/master/system/i386/microvm.html) lacks PCI/ACPI/hotplug and snapshot docs. Host: libvirt 12.10.0, QEMU 11.2.0 installed; `libvirt-guests` disabled; no guest defined.

### smolvm

`smolvm machine pause`/`resume` saves/restores RAM, disks, and state (failed resume keeps state; needs `--branchable`; [pause-resume](https://github.com/smol-machines/smolvm/blob/main/docs/pause-resume.md)). Notes "host, CPU and device compatibility restrictions" (reboots/kernels unmentioned). Linux KVM, Apple Silicon, Windows; Apache-2.0; v1.46.3 (2026-12-29; [README](https://github.com/smol-machines/smolvm)). [Arch repo](https://github.com/smol-machines/smolvm/blob/main/docs/install-arch.md) sets `SigLevel = Optional TrustAll` (unsigned) and AUR lacks snapshots; test via pinned release + SHA-256.

### Cloud Hypervisor

Pauses, saves config/RAM/devices to dir, restores paused; guest clock advances by suspended time by default ([snapshot_restore](https://github.com/cloud-hypervisor/cloud-hypervisor/blob/main/docs/snapshot_restore.md)). Host kernels, compat, virtiofs unmentioned; needs custom images, networking, lifecycle services.

### Edera

Docs: v1.14 (2026-12-04) suspends/resumes KVM/Xen PV zones (disk persistence unstated; [release notes](https://docs.edera.dev/reference/release-notes/v1.14.0/)). `protect zone export` dumps RAM/CPU/devices/workloads, rejects host mounts/passthrough, assigns new ID + default-network IP on import ([CLI](https://docs.edera.dev/reference/cli/v1.14.0/)). Defaults to Xen (host boots Edera kernel); KVM is Early Access / non-production ([installer](https://docs.edera.dev/guides/install/edera-installer/)). [No-K8s guide](https://docs.edera.dev/guides/standalone/no-kubernetes/) uses AWS image; needs registry key; no pricing/Arch info. More host changes/deps than libvirt.

### Firecracker

Cross-kernel loads documented unstable (KVM state semantics may change; only 5.10→6.1 on 3 server types listed without guarantee; [versioning](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/versioning.md)). Open vsock closes; network may drop ([snapshots](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/snapshot-support.md)).

### libkrun and Kata Containers

Open: [libkrun #748](https://github.com/libkrun/libkrun/issues/748) (June 2026: macOS only) and [Kata #13653](https://github.com/kata-containers/kata-containers/issues/13653). smolvm ships a snapshot-enabled libkrun fork.

### CRIU

Daemon worker holds `io_uring` (host), unsupported by CRIU (open request [#2131](https://github.com/checkpoint-restore/criu/issues/2131); 2021 [PR #1597](https://github.com/checkpoint-restore/criu/pull/1597) closed unmerged), also blocking CRIU container checkpoints. Checkpointing agents alone severs pipes and breaks boot-ID/start-time tracking. Host Claude/Codex/OpenCode held no `io_uring` (other obstacles untested).

## Limits of any virtual machine

Provider connections drop (waiting agents retry/fail; local commands continue); clock timeouts/schedules can fire and tokens can expire; whole-VM suspend (separate suspension needs one VM per agent group); guest kernel updates still need guest reboot; RAM images hold credentials (require private perms, disk encryption, post-use deletion); no direct host file/GPU/desktop access.

## Test plan

Use a new VM + isolated `PASEO_HOME` (never touch port 6767):
1. Start 1 Claude + 1 Codex mid-turn, counter shell, build, and terminal; record PIDs, guest boot ID, and counter.
2. Suspend/resume without host reboot: PIDs and boot ID must stay unchanged, counter gap-free.
3. Verify TPUI reconnects, agents finish or recover on a new message, 0 duplicate messages/commands.
4. Repeat across same-kernel and new-kernel host reboots; record image size, save/resume times, and clock drift.
5. Reject if step 4 fails or a failed resume loses saved state.

## Possible TurboPaseo features

- **`tp reboot`:** list affected commands/terminals/agents, confirm, stop daemon cleanly, reboot (no VM).
- **Safe plain reboot:** record running agents before systemd signals them.
- **Suspendable host:** TPUI-managed VM daemon suspend/resume (only if test plan passes).
