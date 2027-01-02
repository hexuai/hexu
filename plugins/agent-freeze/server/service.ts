import type { PluginServerContext } from "@getpaseo/plugin/server";
import type { Capabilities, Dashboard, Kind, Mode, Target } from "../shared/types";
import { diskKind, guestDriver, Microvm, Native, sameTree, type Binding, type Scan } from "./drivers";
import { Store, summary, type Saved } from "./store";

type Api = PluginServerContext["paseo"];
type Agent = NonNullable<Awaited<ReturnType<ReturnType<Api["agents"]["ref"]>["refresh"]>>>["agent"];
export function manager(agent: Pick<Agent, "labels" | "metadata">) {
  return ["manager", "paseo-manager"].some(
    (key) =>
      agent.labels?.role === key || (agent.metadata?.[key] as { role?: string } | undefined)?.role === "manager"
  );
}
function machine(agent: Agent): Binding | undefined {
  const value = agent.metadata?.["agent-freeze"] as { machine?: Binding } | undefined;
  const m = value?.machine;
  if (!m) return;
  if (!/^hexu-[a-z0-9-]+$/.test(m.name) || !m.owner || typeof m.branchable !== "boolean")
    throw Error("Invalid dedicated machine");
  return m;
}
function providerCheckpoint(r: Saved) {
  return r.kind === "durable-session" || r.kind === "microvm-durable-session";
}
export function reconcile(r: Saved, scan: Scan) {
  const tree = scan.trees[r.agentId];
  if (r.machine) return false;
  if (
    r.mode === "suspend" &&
    r.status === "preparing" &&
    r.boot === scan.boot &&
    sameTree(r.tree, tree) &&
    tree?.stopped
  ) {
    r.tree = tree;
    r.engine = tree.group ? "cgroup.freeze" : "SIGSTOP";
    r.status = "frozen";
    return true;
  }
  if (r.mode === "checkpoint" && r.status === "preparing" && providerCheckpoint(r) && !tree && r.session) {
    r.status = "checkpointed";
    return true;
  }
  if (r.mode === "suspend" && r.status === "frozen" && (r.boot !== scan.boot || !sameTree(r.tree, tree))) {
    r.status = "stale";
    r.reason = r.boot !== scan.boot ? "Memory freezes end on reboot" : "Process exited or changed identity";
    return true;
  }
  return false;
}

export class Service {
  private busy = false;
  private listeners = new Set<() => void>();
  constructor(readonly store: Store, readonly native = new Native()) {}
  get subscriberCount(): number {
    return this.listeners.size;
  }
  subscribe(refresh: () => void) {
    this.listeners.add(refresh);
    return () => {
      this.listeners.delete(refresh);
    };
  }
  private async change<T>(action: () => Promise<T>) {
    if (this.busy) throw Error("Another freeze operation is pending");
    this.busy = true;
    try {
      return await action();
    } finally {
      this.busy = false;
      for (const refresh of this.listeners) refresh();
    }
  }
  async capabilities(id?: string, api?: Api): Promise<Capabilities> {
    const driver = id ? this.driver(id) : this.native;
    try {
      if (api && id && !driver.guest) {
        const a = (await api.agents.ref(id).refresh())?.agent;
        if (!a || a.id !== id || a.internal || a.archivedAt || manager(a)) throw Error("Protected or missing agent");
        const binding = machine(a);
        if (binding) {
          const vm = new Microvm(driver, binding);
          await vm.check(id, "running");
          return await vm.capabilities(await vm.discoverTree(), !!a.persistence?.sessionId);
        }
      }
      return await driver.capabilities(await driver.discoverTree());
    } catch (e) {
      return {
        memory: null,
        disk: "session-durable",
        freezer: "Unavailable",
        criu: "Unavailable",
        diagnostic: "Agent Freeze is unavailable. " + (e instanceof Error ? e.message : String(e)),
      };
    }
  }
  private driver(id: string) {
    const guest = this.store.guest(id);
    return guest ? guestDriver(this.native, id, guest) : this.native;
  }
  private async records(scan: Scan) {
    const entries = [];
    for (const r of this.store.all()) {
      if (!this.busy && (!r.guest || JSON.stringify(r.guest) === JSON.stringify(this.store.guest(r.agentId)))) {
        const current = r.guest ? await this.driver(r.agentId).discoverTree() : scan;
        if (!this.busy && reconcile(r, current)) this.store.write(r);
      }
      entries.push(summary(r));
    }
    return entries;
  }
  async list() {
    return { records: await this.records(await this.native.discoverTree()) };
  }
  async dashboard(api: Api, selected?: string): Promise<Dashboard> {
    const caps = await this.capabilities(selected);
    const active: Target[] = [];
    if (!caps.memory) return { ...caps, active, records: this.store.all().map(summary) };
    const scan = await this.native.discoverTree();
    const records = await this.records(scan);
    const add = async (a: Agent) => {
      if (a.archivedAt || a.internal || manager(a) || records.some((r) => r.agentId === a.id)) return;
      const driver = this.driver(a.id);
      const view = driver.guest ? await driver.discoverTree() : scan;
      const probe = driver.guest ? await driver.capabilities(view) : caps;
      const tree = view.trees[a.id];
      const vm = driver.guest ? undefined : machine(a);
      if (!tree && !vm) return;
      if (vm) {
        if (!vm.branchable && !a.persistence?.sessionId) return;
        try {
          await new Microvm(driver, vm).check(a.id, "running");
        } catch {
          return;
        }
      }
      active.push({
        agentId: a.id,
        title: a.title || a.id,
        treePids: tree?.members.map((m) => m.pid) || [],
        driver: vm ? "microvm" : probe.memory!,
        canPause: !vm || vm.branchable,
        disk: diskKind(probe, tree, !!a.persistence?.sessionId, vm, driver.guest),
      });
    };
    if (selected) {
      const snapshot = await api.agents.ref(selected).refresh();
      if (snapshot) await add(snapshot.agent);
    } else {
      let cursor: string | undefined;
      do {
        const page = await api.agents.list({ includeBackground: true, page: { limit: 200, cursor } });
        for (const entry of page.entries) await add(entry.agent);
        cursor = page.pageInfo.nextCursor ?? undefined;
      } while (cursor);
    }
    return { ...caps, active, records };
  }
  freeze(api: Api, id: string, mode: Mode, trim = false, expected?: Kind, caller?: string) {
    return this.change(async () => {
      if (caller === id) throw Error("Cannot freeze yourself");
      if (this.store.read(id)) throw Error("Agent already has a freeze record");
      const ref = api.agents.ref(id);
      const a = (await ref.refresh())?.agent;
      if (!a || a.id !== id || a.archivedAt || a.internal || manager(a)) throw Error("Protected or missing agent");
      const native = this.driver(id);
      const scan = await native.discoverTree();
      const tree = scan.trees[id];
      const vm = native.guest ? undefined : machine(a);
      if (!tree && !vm) throw Error("No exclusive tagged process tree");
      const backend = vm ? new Microvm(native, vm) : native;
      if (backend instanceof Microvm) await backend.check(id, "running");
      const caps = await backend.capabilities(scan);
      const disk = mode === "checkpoint";
      if (!caps.memory && (!vm || !disk)) throw Error(caps.freezer);
      const kind = !disk
        ? "memory"
        : expected === "durable-session" && !vm && a.persistence?.sessionId
        ? "durable-session"
        : diskKind(caps, tree, !!a.persistence?.sessionId, vm, native.guest);
      if (!kind || (expected && expected !== kind))
        throw Error("Requested checkpoint engine unavailable. Refresh.");
      const session = a.persistence?.sessionId
        ? {
            provider: a.provider,
            sessionId: a.persistence.sessionId,
            nativeHandle: a.persistence.nativeHandle,
            cwd: a.cwd,
            model: a.model,
            effort: a.effectiveThinkingOptionId ?? a.thinkingOptionId ?? null,
            env: { HEXU_AGENT_ID: id, PASEO_AGENT_ID: id },
          }
        : undefined;
      const r: Saved = {
        version: kind === "microvm-snapshot" ? 2 : 1,
        agentId: id,
        workspaceId: a.workspaceId ?? null,
        timestamp: new Date().toISOString(),
        mode: disk ? "checkpoint" : "suspend",
        status: "preparing",
        tree,
        rootPid: tree?.members[0].pid ?? null,
        treePids: tree?.members.map((m) => m.pid) ?? [],
        boot: scan.boot,
        engine: vm && !disk ? "machine pause" : kind,
        kind,
        machine: vm,
        guest: native.guest,
        driver:
          disk && native.guest && "machine" in native.guest
            ? "microvm"
            : kind === "criu-image"
            ? native.guest
              ? "wsl2-criu"
              : "linux-criu"
            : vm
            ? "microvm"
            : caps.memory!,
        size: 0,
        session: disk ? session : undefined,
        checkpointPath: this.store.prepare(id, disk),
      };
      this.store.write(r);
      try {
        if (disk) {
          if (providerCheckpoint(r) && a.activeTurn) await ref.cancel();
          await backend.suspendDisk(r);
          r.status = "checkpointed";
          r.size = this.store.syncImages(id);
        } else {
          await backend.suspendMemory(r, trim);
          r.status = "frozen";
          r.treePids = r.tree?.members.map((m) => m.pid) ?? [];
        }
        this.store.write(r);
        return summary(r);
      } catch (error) {
        if (!disk && r.status === "frozen") await backend.resumeMemory(r);
        if (!disk || (r.status === "preparing" && !vm && sameTree(tree, (await native.discoverTree()).trees[id])))
          this.store.remove(id);
        throw error;
      }
    });
  }
  resume(api: Api, id: string) {
    return this.change(async () => {
      const r = this.store.read(id);
      if (!r) throw Error("No freeze record");
      const native = this.driver(id);
      if (JSON.stringify(native.guest) !== JSON.stringify(r.guest)) throw Error("Guest mapping changed");
      const scan = await native.discoverTree();
      if (reconcile(r, scan)) this.store.write(r);
      if (r.status !== "checkpointed" && r.status !== "frozen")
        throw Error(r.reason || "Inspect incomplete operation");
      const backend = r.machine ? new Microvm(native, r.machine) : native;
      if (r.mode === "suspend") await backend.resumeMemory(r);
      else {
        if (scan.trees[id] && !r.machine) throw Error("Agent already running");
        const ref = api.agents.ref(id);
        const a = (await ref.refresh())?.agent;
        if (!a || a.id !== id || a.internal || a.archivedAt || (a.workspaceId ?? null) !== r.workspaceId || manager(a))
          throw Error("Agent identity changed");
        if (r.machine) {
          const current = machine(a);
          if (
            current?.name !== r.machine.name ||
            current.owner !== r.machine.owner ||
            current.branchable !== r.machine.branchable ||
            current.overlay !== r.machine.overlay ||
            current.socket !== r.machine.socket
          )
            throw Error("Dedicated machine binding changed");
        }
        if (
          providerCheckpoint(r) &&
          (!r.session ||
            r.session.sessionId !== a.persistence?.sessionId ||
            a.provider !== r.session.provider ||
            a.cwd !== r.session.cwd ||
            a.activeTurn)
        )
          throw Error("Provider session changed or busy");
        r.status = "restoring";
        this.store.write(r);
        try {
          await backend.resumeDisk(r);
          if (providerCheckpoint(r)) {
            const result = await ref.reload();
            if (result?.agent.persistence?.sessionId !== r.session?.sessionId)
              throw Error("Session did not reopen");
          }
        } catch (error) {
          r.status = "checkpointed";
          this.store.write(r);
          throw error;
        }
      }
      this.store.remove(id);
      return { agentId: id, driver: r.driver, kind: r.kind, status: "resumed" };
    });
  }
  delete(id: string) {
    return this.change(async () => {
      const r = this.store.read(id);
      if (!r || !["checkpointed", "stale"].includes(r.status)) throw Error("No deletable checkpoint");
      this.store.remove(id);
      return { agentId: id, deleted: true };
    });
  }
}
