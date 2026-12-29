# Suspending agents across a host reboot

Checked 2026-12-29. Goal: save running agents with everything they started, reboot the host
into a new kernel, and continue the same processes.

Nothing here has been tested with TurboPaseo. Sources:

- "Host": read-only checks on the development host (CachyOS, kernel 7.4.0) running the
  `v0.23.0-tp-6` daemon.
- "Code": the pinned Paseo at `6634e555f`.
- "Published": the linked page, not checked here.

## Recommendation

Run the daemon, its agents and their repositories in one KVM virtual machine, connect to it from
TPUI as another host, and suspend the whole machine before the reboot.

1. Test libvirt with QEMU first: the only candidate whose documentation covers restoring
   guests after a host reboot.
2. Test smolvm second: the closest microVM match. One command saves RAM, disks and execution
   state, without Kubernetes.
3. Leave out Firecracker, whose documentation calls snapshots across host kernels unstable.

Agents already on the host cannot move into a virtual machine without a restart. Use
[restart recovery](#restart-recovery-today) for them.

## Restart recovery today

It starts new processes from saved sessions; memory, running
commands and terminals are lost. From the code, except where marked:

- With `agents.resumeOnStartup`, the next daemon reopens agents that were mid-turn and sends each
  the resume prompt, four at a time. Queued messages survive.
- An agent that ended its turn to wait for a background command counts as idle and gets no prompt.
- `tp stop` records running agents before closing them. On a plain reboot, systemd signals
  every process in the daemon's scope at once and kills the rest after 10 seconds (host). An agent that exits
  before it is recorded can count as failed and is then not resumed (not reproduced).

Before a reboot, run `tp stop` from a terminal outside Paseo.

## Options

| Option | Saves RAM to disk | Restore under a new host kernel | Fit |
| --- | --- | --- | --- |
| [libvirt with QEMU](#libvirt-with-qemu) | Yes | Host reboot documented, kernel change not mentioned | Test first |
| [smolvm](#smolvm) | Yes | Not mentioned | Test second |
| [Cloud Hypervisor](#cloud-hypervisor) | Yes | Not mentioned | Fallback, needs our own tooling |
| [Edera](#edera) | Yes, by export | Not mentioned | Poor for a desktop |
| [Firecracker](#firecracker) | Yes | Documented as unstable | No |
| [libkrun and Kata Containers](#libkrun-and-kata-containers) | In development | Not mentioned | Not yet |
| [CRIU or a container checkpoint](#criu) | Yes | Not checked | Blocked by `io_uring` |
| Hibernation | Yes | No: the saved kernel comes back | No |
| Cgroup freezer, `SIGSTOP`, suspend to RAM | No | No | No |

### libvirt with QEMU

- `virsh managedsave` saves and stops a guest; the next start continues from there
  ([virsh](https://libvirt.org/manpages/virsh.html)).
- `libvirt-guests` does this at shutdown with `ON_SHUTDOWN=suspend` and starts guests with
  `ON_BOOT=start`. `SHUTDOWN_TIMEOUT` applies to shutdown, not suspend.
  `SYNC_TIME` needs a guest agent
  ([libvirt-guests](https://libvirt.org/manpages/libvirt-guests.html)).
- Keep repositories on the guest's own disk. virtiofsd before 1.11 cannot be saved
  ([libvirt](https://libvirt.org/kbase/virtiofs)); later versions need the shared directory
  exactly as it was at the save
  ([virtiofsd](https://docs.rs/crate/virtiofsd/latest/source/doc/migration.md)).
- Host: libvirt 12.10.0 and QEMU 11.2.0 installed, `libvirt-guests` disabled, no guest
  defined.

Use a standard machine type: QEMU's [`microvm`](https://www.qemu.org/docs/master/system/i386/microvm.html) has no PCI,
ACPI or hotplug, and its documentation does not mention snapshots.

### smolvm

- `smolvm machine pause` saves RAM, disks and execution state, then stops the machine;
  `smolvm machine resume` restores them. A failed resume keeps the saved state.
  Start the machine with `--branchable`
  ([pause and resume](https://github.com/smol-machines/smolvm/blob/main/docs/pause-resume.md)).
- Restoring has "host, CPU and device compatibility restrictions"; host
  reboots and kernel changes are not mentioned.
- It runs on Linux (KVM), Apple Silicon and Windows, under Apache-2.0
  ([README](https://github.com/smol-machines/smolvm)). Version 1.46.3 is from 2026-12-29.
- The [Arch repository](https://github.com/smol-machines/smolvm/blob/main/docs/install-arch.md) sets
  `SigLevel = Optional TrustAll`, so pacman accepts unsigned packages from it, and the
  project says snapshots do not work with the AUR packages. Test with a release file at a
  pinned version and SHA-256.

### Cloud Hypervisor

It pauses a guest, writes configuration, memory and device state to a directory, and restores it
paused. By default the guest clock advances by the suspended time
([snapshot and restore](https://github.com/cloud-hypervisor/cloud-hypervisor/blob/main/docs/snapshot_restore.md)).
Host kernels, version compatibility and virtiofs are not mentioned. We would supply
images, networking and suspend and resume services.

### Edera

From Edera's own documentation:

- Edera 1.14 (2026-12-04) can suspend and resume zones on KVM and Xen PV
  ([release notes](https://docs.edera.dev/reference/release-notes/v1.14.0/)); whether memory goes to disk is not said.
- `protect zone export` writes memory, processors, devices and workloads to a file, but refuses zones
  with host path mounts or passed-through devices. An imported zone gets a new ID and, on the default
  network, a new address ([CLI](https://docs.edera.dev/reference/cli/v1.14.0/)).
- Zones use Xen by default: the host boots under Xen with Edera's kernel. KVM support is
  "Early Access" and "not intended for production use"
  ([installer](https://docs.edera.dev/guides/install/edera-installer/)).
- Kubernetes is optional, but the
  [guide without it](https://docs.edera.dev/guides/standalone/no-kubernetes/) uses an AWS image.
  Installation needs a registry key from Edera. The pages read mention neither price nor Arch.

Edera isolates server workloads. Export could work in principle, but needs more
host changes and an external dependency for the same result as libvirt.

### Firecracker

Firecracker calls loading across host kernels "unstable", because saved KVM
state may change meaning
([versioning](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/versioning.md)).
One combination is listed as working, without guarantee: kernel 5.10 to 6.1 on three server types.
Open vsock connections close, and network connections may not survive
([snapshots](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/snapshot-support.md)).

### libkrun and Kata Containers

Both have open requests: [libkrun #748](https://github.com/libkrun/libkrun/issues/748) (June 2026 status:
working on macOS only) and
[Kata #13653](https://github.com/kata-containers/kata-containers/issues/13653). smolvm ships its own
libkrun fork with snapshots.

### CRIU

- The daemon's worker holds an `io_uring` (host). CRIU support is an
  [open request](https://github.com/checkpoint-restore/criu/issues/2131); the
  [2021 implementation](https://github.com/checkpoint-restore/criu/pull/1597) was closed
  unmerged. This also blocks container checkpoints that use CRIU.
- Saving one agent without the daemon would cut the pipes between them. The daemon identifies processes
  by boot ID and start time, so it would not recognize an agent restored after a reboot.
- The Claude, Codex and OpenCode processes on the host held no `io_uring`. Other obstacles
  were not tested.

## Limits of any virtual machine

- Connections to model providers drop: a waiting agent has to retry and its turn may
  fail. Local commands continue.
- Clock-based timeouts and schedules can fire after the resume; access tokens can expire.
- A virtual machine suspends as a whole. Separate suspension needs one per group of agents.
- Updating the guest's own kernel still needs a guest reboot.
- The saved file holds all RAM, including credentials. It needs private permissions and an
  encrypted disk, and must be deleted after use.
- Agents lose direct access to the host's files, GPU and desktop.

## Test plan

Use a new virtual machine with its own `PASEO_HOME`. Leave the daemon on port 6767 alone.

1. Start one Claude and one Codex agent mid-turn, a shell writing a counter to a file, a build
   and a terminal.
2. Record process IDs, the guest's boot ID and the counter.
3. Suspend and resume without a host reboot. Process IDs and boot ID must be unchanged, and
   the counter must continue without gap or restart.
4. Check that TPUI reconnects, both agents finish their turn or report an error that a new
   message recovers from, and no message or command runs twice.
5. Repeat with the host rebooted into the same kernel, then a different one.
6. Record saved file size, time to save and resume, and clock error after resume.

Reject a candidate that fails step 5 or loses its saved state when a resume fails.

## Possible TurboPaseo features

- **`tp reboot`:** list commands, terminals and agents that would be lost, ask for
  confirmation, stop the daemon cleanly, reboot. Needs no virtual machine.
- **Safe plain reboot:** record running agents before systemd signals them, so recovery does not
  depend on `tp stop`.
- **Suspendable host:** create a virtual machine with the daemon and suspend or resume it from TPUI.
  Build it only if the test plan passes.
