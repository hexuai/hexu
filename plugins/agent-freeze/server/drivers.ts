import { execFile } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { createReadStream, existsSync, lstatSync, realpathSync, unlinkSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, isAbsolute, join } from "node:path";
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
const HELPER = "hexu-agent-freeze";
// hexu-server names the helper it ships in HEXU_FREEZE_HELPER. Other daemons need one on PATH or from Cargo.
export function helperPath(platform: string = process.platform, env = process.env): string {
  const name = HELPER + (platform === "win32" ? ".exe" : "");
  const chosen = env.HEXU_FREEZE_HELPER;
  const folders = (env.PATH ?? "").split(delimiter).filter((folder) => isAbsolute(folder));
  folders.push(join(env.CARGO_HOME || join(homedir(), ".cargo"), "bin"));
  const found = chosen || folders.map((folder) => join(folder, name)).find((file) => existsSync(file));
  if (found && (!isAbsolute(found) || existsSync(found))) return found;
  throw Error(
    (chosen ? "HEXU_FREEZE_HELPER names a missing file: " + chosen : "Helper program " + name + " not found") +
      ". Update hexu-server to 1.0.4 or later, or build the helper as the plugin's README describes."
  );
}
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
// CRIU assigns new host PIDs. Compare the rooted process names and
// parent-child edges without depending on scan order among siblings.
function shape({ members }: Tree) {
  const children = new Map<number, Tree["members"]>();
  for (const member of members) {
    const siblings = children.get(member.parent) ?? [];
    siblings.push(member);
    children.set(member.parent, siblings);
  }
  function visit(member: Tree["members"][number]): string {
    return JSON.stringify(member.name) + "[" + (children.get(member.pid) ?? []).map(visit).sort().join(",") + "]";
  }
  return visit(members[0]);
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
  private async invoke(...args: string[]) {
    return this.command(this.guest ? HELPER : helperPath(this.platform), args);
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
    if (
      !restored?.image ||
      !r.tree ||
      restored.members.length !== r.tree.members.length ||
      shape(restored) !== shape(r.tree)
    )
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

export type Folder = { host: string; guest: string; mode: string };
type Machine = {
  name: string;
  labels: Record<string, string>;
  state: string;
  branchable: boolean;
  created_at: number;
  mounts: number;
  shared_folders: Folder[];
};
const marker = "hexu-cryo-checkpoint";

function volumes(folders: Folder[]) {
  return folders.flatMap(({ host, guest, mode }) => {
    if (
      !["ro", "rw"].includes(mode) ||
      !guest.startsWith("/") ||
      guest.includes(":") ||
      !lstatSync(host).isDirectory() ||
      realpathSync(host) !== host
    )
      throw Error("Unsupported or changed machine mount");
    return ["--volume", [host, guest, mode].join(":")];
  });
}

async function digest(path: string) {
  const stat = lstatSync(path);
  if (!stat.isFile() || !stat.size) throw Error("Invalid machine checkpoint");
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(path)) hash.update(chunk);
  return hash.digest("hex");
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
        ? "Disk resume replaces the dedicated stopped machine from its checkpoint. Keep host mounts unchanged."
        : session
        ? "Session only. Running commands end."
        : "No resumable session or machine snapshot support.",
    };
  }
  private async lookup(id: string): Promise<Machine | undefined> {
    if (!/^hexu-[a-z0-9-]+$/.test(this.binding.name)) throw Error("Invalid machine name");
    const inventory: Machine[] = JSON.parse(await this.native.command("smolvm", ["machine", "ls", "--json"]));
    const machines = inventory.filter((m) => m.name === this.binding.name);
    if (!machines.length) return;
    const m = machines[0];
    if (
      machines.length !== 1 ||
      !this.binding.owner ||
      m.labels?.["hexu-ui"] !== this.binding.owner ||
      m.labels?.["hexu-agent-id"] !== id ||
      // --branchable is a launch option. Paused and stopped rows can report false.
      (m.state === "running" && m.branchable !== this.binding.branchable)
    )
      throw Error("Machine ownership, state or snapshot support changed");
    return m;
  }
  async check(id: string, state: string) {
    const m = await this.lookup(id);
    if (m?.state !== state) throw Error("Machine missing or state changed");
    return m;
  }
  private command(op: string, ...args: string[]) {
    return this.native.command("smolvm", ["machine", op, "--name", this.binding.name, ...args]);
  }
  private async change(r: Saved, from: string, op: string, to: string) {
    await this.check(r.agentId, from);
    await this.command(op);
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
    if (r.kind !== "microvm-snapshot") return this.change(r, "running", "stop", "stopped");
    if (!this.binding.branchable) throw Error("Start a dedicated machine with --branchable");
    const source = await this.check(r.agentId, "running");
    if (!Number.isSafeInteger(source.created_at)) throw Error("Missing machine identity");
    if (source.mounts !== source.shared_folders.length) throw Error("Unsupported machine mount");
    volumes(source.shared_folders);
    const path = join(r.checkpointPath, "machine.checkpoint");
    await this.command("checkpoint", "--host-mounts", "--output", path);
    const current = await this.check(r.agentId, "running");
    if (current.created_at !== source.created_at) throw Error("Machine identity changed");
    await this.command("stop");
    const sha256 = await digest(path);
    const stopped = await this.check(r.agentId, "stopped");
    if (source.created_at !== stopped.created_at) throw Error("Machine identity changed");
    await this.command("update", "--label", marker + "=" + sha256);
    r.snapshot = { sha256, labels: source.labels, createdAt: source.created_at, folders: source.shared_folders };
  }
  async resumeDisk(r: Saved) {
    if (r.kind !== "microvm-snapshot") return this.change(r, "stopped", "start", "running");
    if (r.version === 1) return this.resumeMemory(r);
    const path = join(r.checkpointPath, "machine.checkpoint");
    const image = r.snapshot;
    if (
      !this.binding.branchable ||
      !image ||
      image.labels["hexu-ui"] !== this.binding.owner ||
      image.labels["hexu-agent-id"] !== r.agentId ||
      image.sha256 !== (await digest(path))
    )
      throw Error("Invalid machine checkpoint");
    const mounts = volumes(image.folders);
    const m = await this.lookup(r.agentId);
    // create --from reserves a new name. Only replace the stopped source
    // marked for this exact image, never an unrelated or live machine.
    if (m && m.labels[marker] !== image.sha256) throw Error("Machine checkpoint label changed");
    if (m && (m.state === "stopped" || m.state === "created")) {
      if (JSON.stringify(volumes(m.shared_folders)) !== JSON.stringify(mounts))
        throw Error("Machine mounts changed");
      if (m.state === "stopped") {
        if (m.created_at !== image.createdAt) throw Error("Machine identity changed");
        await this.command("rm", "--force");
      }
    } else if (m) throw Error("Machine state changed");
    if (!m || m.state === "stopped") {
      const labels = { ...image.labels, [marker]: image.sha256 };
      await this.command(
        "create",
        "--from",
        path,
        "--keep-identity",
        ...mounts,
        ...Object.entries(labels).flatMap(([key, value]) => ["--label", key + "=" + value])
      );
    }
    const created = await this.check(r.agentId, "created");
    if (created.labels[marker] !== image.sha256) throw Error("Machine checkpoint label changed");
    await this.command("start", "--branchable");
    await this.check(r.agentId, "running");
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
