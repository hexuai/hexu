import { execFile } from "node:child_process";
import { randomUUID } from "node:crypto";
import { unlinkSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import type { Capabilities, Driver, Kind } from "../shared/types";
import type { Saved } from "./store";

export type Tree = {
  members: { pid: number; parent: number; born: string; name: string }[];
  group: string | null;
  image: boolean;
  stopped?: boolean;
};
export type Scan = { trees: Record<string, Tree>; group: boolean; boot: string };
export type Binding = {
  name: string;
  owner: string;
  socket?: string;
  overlay?: string;
  branchable: boolean;
};
export type Run = (command: string, args: string[]) => Promise<string>;
export const run: Run = (command, args) =>
  new Promise((resolve, reject) => {
    execFile(
      command,
      args,
      { windowsHide: true, timeout: 120_000, maxBuffer: 8 * 1024 * 1024 },
      (err, out, stderr) => {
        if (!err) resolve(out);
        else reject(Error((stderr.trim() || command + " failed (" + err.code + ")").slice(0, 420)));
      }
    );
  });
export function hostDriver(platform: string): Driver | null {
  if (platform === "linux") return "linux-cgroup";
  if (platform === "win32") return "windows-win32";
  if (platform === "darwin") return "macos-posix";
  return null;
}
export function sameTree(a?: Tree, b?: Tree) {
  return (
    !!a &&
    !!b &&
    a.members.length === b.members.length &&
    a.members.every((m) =>
      b.members.some((n) => m.pid === n.pid && m.born === n.born && m.name === n.name && m.parent === n.parent)
    )
  );
}
export interface FreezeDriver {
  capabilities(scan: Scan): Promise<Capabilities>;
  discoverTree(): Promise<Scan>;
  suspendMemory(record: Saved, trim: boolean): Promise<void>;
  resumeMemory(record: Saved): Promise<void>;
  suspendDisk(record: Saved): Promise<void>;
  resumeDisk(record: Saved): Promise<void>;
}

export class Native implements FreezeDriver {
  constructor(readonly command: Run = run, readonly platform = process.platform, readonly guest?: Guest) {}
  private invoke(...args: string[]) {
    const name = "hexu-agent-freeze" + (this.platform === "win32" ? ".exe" : "");
    const helper =
      process.env.HEXU_FREEZE_HELPER || join(process.env.CARGO_HOME || join(homedir(), ".cargo"), "bin", name);
    return this.command(this.guest ? "hexu-agent-freeze" : helper, args);
  }
  async discoverTree(): Promise<Scan> {
    return JSON.parse(await this.invoke("scan"));
  }
  async capabilities(scan: Scan): Promise<Capabilities> {
    const memory = hostDriver(this.platform);
    const result: Capabilities = {
      memory,
      disk: "session-durable",
      criu: "Linux only",
      freezer: "Linux only",
      diagnostic: "Disk saves the provider session. Running commands end.",
    };
    if (this.platform === "linux") {
      result.freezer = scan.group
        ? "Writable cgroup v2 detected. Requires an exclusive leaf."
        : "No delegated cgroup.freeze. Using SIGSTOP/SIGCONT.";
      try {
        await this.command("nsenter", ["--version"]);
        await this.command("unshare", [
          "-Urpf",
          "--mount-proc",
          "criu",
          "check",
          "--no-default-config",
          "--unprivileged",
          "--feature",
          "mem_dirty_track",
        ]);
        result.criu = "Namespace probe passed. Images require an isolated launch and persistent stdio.";
        result.disk = "process-image";
      } catch (e) {
        result.criu = "Check CRIU, user namespaces and ptrace. " + String(e);
      }
    }
    result.engines = [];
    if (memory) {
      result.engines.push({
        driver: memory,
        mode: "memory",
        kind: "process-image",
        detail:
          this.platform === "linux"
            ? result.freezer
            : this.platform === "win32"
            ? "NT suspend/resume. Optional working set trim."
            : "SIGSTOP/SIGCONT",
      });
      result.engines.push({
        driver: memory,
        mode: "disk",
        kind: "session-durable",
        detail: "Requires provider persistence and reload",
      });
      if (result.disk === "process-image")
        result.engines.push({
          driver: this.guest ? ("machine" in this.guest ? "microvm" : "wsl2-criu") : "linux-criu",
          mode: "disk",
          kind: "process-image",
          detail: result.criu,
        });
    }
    return result;
  }
  async suspendMemory(r: Saved, trim: boolean) {
    r.tree = JSON.parse(await this.invoke("freeze", r.agentId, JSON.stringify(r.tree), trim ? "trim" : ""));
    r.engine = r.tree?.group ? "cgroup.freeze" : this.platform === "win32" ? "NtSuspendProcess" : "SIGSTOP";
  }
  async resumeMemory(r: Saved) {
    await this.invoke("resume", r.agentId, JSON.stringify(r.tree));
  }
  async suspendDisk(r: Saved) {
    if (r.kind === "criu-image" || r.kind === "microvm-guest-criu") {
      await this.invoke("dump", r.agentId, JSON.stringify(r.tree), await this.images(r));
    } else {
      const scan = await this.discoverTree();
      const tree = scan.trees[r.agentId];
      if (tree) {
        if (!sameTree(tree, r.tree)) throw Error("Agent tree changed during cancellation");
        await this.invoke("terminate", r.agentId, JSON.stringify(tree));
      }
    }
  }
  async resumeDisk(r: Saved) {
    if (r.kind !== "criu-image" && r.kind !== "microvm-guest-criu") return;
    await this.invoke("restore", await this.images(r));
    const restored = (await this.discoverTree()).trees[r.agentId];
    if (!restored?.image || restored.members.length !== r.tree?.members.length)
      throw Error("Cannot verify restored tree. Inspect restore.log before retrying.");
  }
  private async images(r: Saved) {
    if (!this.guest) return r.checkpointPath;
    const path = this.guest.directory + "/" + r.agentId;
    const token = randomUUID();
    const file = join(r.checkpointPath, ".mount-check");
    writeFileSync(file, token, { flag: "wx", mode: 0o600 });
    try {
      if ((await this.command("cat", [path + "/.mount-check"])) !== token)
        throw Error("Guest checkpoint mount mismatch");
    } finally {
      unlinkSync(file);
    }
    return path;
  }
}

export type Guest = { directory: string } & ({ distro: string } | { machine: Binding; uid?: number });

// Only the host owner can configure this mapping. Neither tool input nor
// agent metadata can choose a distro, guest executable or mount.
export function guestDriver(host: Native, id: string, guest: Guest) {
  if (!guest.directory.startsWith("/") || guest.directory.includes("..")) throw Error("Invalid guest mount");
  if ("distro" in guest) {
    if (host.platform !== "win32" || !/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(guest.distro))
      throw Error("Invalid WSL distribution");
    return new Native(
      (command, args) => host.command("wsl.exe", ["--distribution", guest.distro, "--exec", command, ...args]),
      "linux",
      guest
    );
  }
  const vm = new Microvm(host, guest.machine);
  const uid = guest.uid ?? 1000;
  if (!Number.isSafeInteger(uid) || uid < 1) throw Error("Expected an unprivileged guest UID");
  return new Native(
    async (command, args) => {
      await vm.check(id, "running");
      return host.command("smolvm", [
        "machine",
        "exec",
        "--name",
        guest.machine.name,
        "--user",
        String(uid),
        "--",
        command,
        ...args,
      ]);
    },
    "linux",
    guest
  );
}

export class Microvm implements FreezeDriver {
  constructor(readonly native: Native, readonly binding: Binding) {}
  discoverTree() {
    return this.native.discoverTree();
  }
  async capabilities(_scan: Scan, session = false): Promise<Capabilities> {
    const engines: NonNullable<Capabilities["engines"]> = [];
    if (this.binding.branchable) {
      engines.push(
        { driver: "microvm", mode: "memory", kind: "process-image", detail: "Pause dedicated machine" },
        { driver: "microvm", mode: "disk", kind: "process-image", detail: "microvm-snapshot" }
      );
    } else if (session) {
      engines.push({ driver: "microvm", mode: "disk", kind: "session-durable", detail: "microvm-durable-session" });
    }
    return {
      memory: this.binding.branchable ? "microvm" : null,
      disk: this.binding.branchable ? "process-image" : "session-durable",
      engines,
      criu: "Configure a dedicated Linux guest for CRIU",
      freezer: this.binding.branchable ? "Machine pause" : "Start a dedicated machine with --branchable",
      diagnostic: this.binding.branchable
        ? "Resume requires the named machine and overlay."
        : session
        ? "Session only. Running commands end."
        : "No resumable session or machine snapshot support.",
    };
  }
  async check(id: string, state: string) {
    if (!/^hexu-[a-z0-9-]+$/.test(this.binding.name)) throw Error("Invalid machine name");
    const inventory = JSON.parse(await this.native.command("smolvm", ["machine", "ls", "--json"]));
    const machines = inventory.filter((m: Binding) => m.name === this.binding.name);
    const m = machines[0];
    if (
      machines.length !== 1 ||
      !this.binding.owner ||
      m.labels?.["hexu-ui"] !== this.binding.owner ||
      m.labels?.["hexu-agent-id"] !== id ||
      m.state !== state ||
      !!m.branchable !== this.binding.branchable
    )
      throw Error("Machine ownership, state or snapshot support changed");
  }
  private async change(r: Saved, from: string, op: string, to: string) {
    await this.check(r.agentId, from);
    await this.native.command("smolvm", ["machine", op, "--name", this.binding.name]);
    await this.check(r.agentId, to);
  }
  async suspendMemory(r: Saved) {
    if (!this.binding.branchable) throw Error("Start a dedicated machine with --branchable");
    await this.change(r, "running", "pause", "paused");
  }
  async resumeMemory(r: Saved) {
    await this.change(r, "paused", "resume", "running");
  }
  async suspendDisk(r: Saved) {
    if (r.kind === "microvm-snapshot") {
      await this.check(r.agentId, "running");
      await this.native.command("smolvm", [
        "machine",
        "checkpoint",
        "--name",
        this.binding.name,
        "--host-mounts",
        "--output",
        join(r.checkpointPath, "machine.checkpoint"),
      ]);
      await this.suspendMemory(r);
    } else await this.change(r, "running", "stop", "stopped");
  }
  async resumeDisk(r: Saved) {
    if (r.kind === "microvm-snapshot") await this.resumeMemory(r);
    else await this.change(r, "stopped", "start", "running");
  }
}

export function diskKind(
  caps: Capabilities,
  tree: Tree | undefined,
  session: boolean,
  machine?: Binding,
  guest?: Guest
): Kind | null {
  if (machine?.branchable) return "microvm-snapshot";
  if (machine) return session ? "microvm-durable-session" : null;
  if (tree?.image && caps.disk === "process-image")
    return guest && "machine" in guest ? "microvm-guest-criu" : "criu-image";
  return session ? "durable-session" : null;
}
