import { expect, test } from "bun:test";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { guestDriver, diskKind, helperPath, hostDriver, Microvm, Native, sameTree, type Tree } from "../server/drivers";
import { manager, reconcile, Service } from "../server/service";
import { Store, type Saved } from "../server/store";

const exe = resolve("server/target/debug/hexu-agent-freeze" + (process.platform === "win32" ? ".exe" : ""));
process.env.HEXU_FREEZE_HELPER = exe;
const tag = "fixture-" + process.pid;
const native = new Native();
const wait = (time: number) => new Promise((r) => setTimeout(r, time));
const fixture: Tree = { members: [{ pid: 42, parent: 2, name: "fixture", born: "1" }], image: false, group: null };
function client(onReload = () => {}) {
  const agent = {
    id: tag,
    provider: "fixture",
    cwd: ".",
    persistence: { sessionId: "session" },
    workspaceId: "work",
  };
  return {
    agents: {
      ref: () => ({
        refresh: async () => ({ agent }),
        reload: async () => {
          onReload();
          return { agent };
        },
      }),
    },
  } as any;
}
async function until(check: () => boolean, timeout = 5000) {
  const deadline = Date.now() + timeout;
  while (Date.now() < deadline) {
    if (check()) return;
    await wait(50);
  }
  throw Error("Timed out waiting for fixture after " + timeout + "ms");
}

test("dispatch and reboot reconciliation", () => {
  expect(["linux", "darwin", "win32", "other"].map(hostDriver)).toEqual([
    "linux-cgroup",
    "macos-posix",
    "windows-win32",
    null,
  ]);
  expect(sameTree(fixture, { ...fixture, members: [{ ...fixture.members[0], born: "2" }] })).toBe(false);
  const scan = { trees: {}, group: false, boot: "new" };
  const record = { mode: "suspend", status: "frozen", boot: "old" } as Saved;
  expect(reconcile(record, scan)).toBe(true);
  expect(record.status).toBe("stale");
  expect(reconcile({ ...record, mode: "checkpoint", status: "checkpointed" }, scan)).toBe(false);
  expect(manager({ labels: { role: "manager" } })).toBe(true);
  expect(manager({ labels: {}, metadata: { "paseo-manager": { role: "manager" } } })).toBe(true);
});

test("finds the helper in order and explains a missing one", async () => {
  const dir = mkdtempSync(join(tmpdir(), "helper-"));
  const name = "hexu-agent-freeze" + (process.platform === "win32" ? ".exe" : "");
  const place = (folder: string) => {
    mkdirSync(join(dir, folder), { recursive: true });
    writeFileSync(join(dir, folder, name), "");
    return join(dir, folder, name);
  };
  const env: NodeJS.ProcessEnv = { PATH: join(dir, "path"), CARGO_HOME: join(dir, "cargo") };
  const find = () => helperPath(process.platform, env);
  try {
    expect(find).toThrow("not found. Update hexu-server to 1.0.4 or later");
    const cargo = place("cargo/bin");
    expect(find()).toBe(cargo);
    const path = place("path");
    expect(find()).toBe(path);
    env.HEXU_FREEZE_HELPER = place("release");
    expect(find()).toBe(join(dir, "release", name));
    env.HEXU_FREEZE_HELPER = join(dir, "gone", name);
    expect(find).toThrow("names a missing file");

    process.env.HEXU_FREEZE_HELPER = env.HEXU_FREEZE_HELPER;
    const caps = await new Service(new Store(join(dir, "data"))).capabilities();
    expect(caps.memory).toBeNull();
    expect(caps.diagnostic).toContain("Update hexu-server to 1.0.4 or later");
  } finally {
    process.env.HEXU_FREEZE_HELPER = exe;
    rmSync(dir, { recursive: true, force: true });
  }
});

test("CRIU verifies restored ancestry even when the process count matches", async () => {
  const tree = (start: number, parents: number[]) => ({
    group: null,
    image: true,
    members: parents.map((p, i) => ({ pid: start + i, parent: start + p, name: "worker", born: "0" })),
  });
  const parents = [-1, 0, 0, 0, 1, 2, 3];
  const original = tree(10, parents);
  let restored = tree(20, [-1, 0, 0, 0, 1, 1, 3]);
  const driver = new Native(async () => JSON.stringify({ trees: { [tag]: restored } }));
  const saved = { kind: "criu-image", tree: original, agentId: tag, checkpointPath: "." } as Saved;
  await expect(driver.resumeDisk(saved)).rejects.toThrow("verify restored tree");
  restored = tree(30, parents);
  await driver.resumeDisk(saved);
});

test("machine pause loses the live branchable flag, including on legacy disk records", async () => {
  let state = "running";
  const calls: string[] = [];
  const binding = { name: "hexu-test", owner: "owner", branchable: true };
  const vm = new Microvm(
    new Native(async (_, args) => {
      if (args[1] === "ls")
        return JSON.stringify([
          { ...binding, state, branchable: state === "running", labels: { "hexu-ui": "owner", "hexu-agent-id": tag } },
        ]);
      calls.push(args[1]);
      if (args[1] === "pause") state = "paused";
      if (args[1] === "resume") state = "running";
      return "";
    }),
    binding
  );
  const r = { version: 1, agentId: tag, checkpointPath: ".", kind: "microvm-snapshot" } as Saved;
  await expect(vm.check("other", "running")).rejects.toThrow();
  await vm.suspendMemory(r);
  await vm.resumeDisk(r);
  expect(calls).toEqual(["pause", "resume"]);
});

for (const lost of [false, true])
  test("portable machine checkpoint after reboot with " + (lost ? "missing" : "stopped") + " source", async () => {
    const dir = mkdtempSync(join(homedir(), "snapshot-"));
    const api = client();
    const machine = { name: "hexu-private", owner: "owner", branchable: true };
    const { agent } = await api.agents.ref(tag).refresh();
    agent.metadata = { "agent-freeze": { machine } };
    const calls: string[] = [];
    let labels: Record<string, string> = { "hexu-ui": "owner", "hexu-agent-id": tag, project: "shared" };
    let state = "running";
    let created = 42;
    const folders = [{ host: realpathSync(dir), guest: "/data", mode: "ro" }];
    let boot = "old";
    let failStart = true;
    const store = new Store(dir);
    const path = join(store.path(tag), "machine.checkpoint");
    const host = new Native(async (command, args) => {
      if (args[0] === "scan") return JSON.stringify({ trees: {}, group: false, boot });
      expect(command).toBe("smolvm");
      const op = args[1];
      if (op === "ls") {
        const branchable = state === "running" || state === "created";
        const row = {
          name: machine.name, labels, state, created_at: created, branchable, mounts: 1, shared_folders: folders,
        };
        return JSON.stringify(state ? [row] : []);
      }
      expect(args.slice(2, 4)).toEqual(["--name", machine.name]);
      calls.push(op);
      if (op === "checkpoint") {
        expect(args.slice(4)).toEqual(["--host-mounts", "--output", path]);
        writeFileSync(path, "image");
      } else if (op === "stop") state = "stopped";
      else if (op === "rm") {
        expect(state).toBe("stopped");
        expect(args.slice(4)).toEqual(["--force"]);
        state = "";
      } else if (op === "update" || op === "create") {
        if (op === "create") {
          expect(state).toBe("");
          expect(args.slice(4, 7)).toEqual(["--from", path, "--keep-identity"]);
          expect(args.slice(7, 9)).toEqual(["--volume", folders[0].host + ":/data:ro"]);
          labels = {};
          state = "created";
        }
        args.forEach((arg, i) => {
          if (arg === "--label") {
            const [key, value] = args[i + 1].split("=");
            labels[key] = value;
          }
        });
      } else if (op === "start") {
        expect(state).toBe("created");
        expect(args[4]).toBe("--branchable");
        if (failStart) throw Error("busy");
        state = "running";
      } else throw Error("Unexpected machine command " + op);
      return "";
    });
    const cold = () => new Service(new Store(dir), host).resume(api, tag);
    try {
      const saved = await new Service(store, host).freeze(api, tag, "checkpoint");
      expect(saved.kind).toBe("microvm-snapshot");
      expect(saved).not.toHaveProperty("snapshot");
      expect(state).toBe("stopped");
      boot = "new";
      machine.owner = "other";
      await expect(cold()).rejects.toThrow("binding");
      machine.owner = "owner";
      labels["hexu-agent-id"] = "other";
      await expect(cold()).rejects.toThrow("ownership");
      labels["hexu-agent-id"] = tag;
      const original = { ...labels };
      delete labels["hexu-cryo-checkpoint"];
      await expect(cold()).rejects.toThrow("label");
      labels = original;
      created++;
      await expect(cold()).rejects.toThrow("identity");
      created--;
      folders[0].mode = "rw";
      await expect(cold()).rejects.toThrow("mounts");
      folders[0].mode = "ro";
      state = "running";
      await expect(cold()).rejects.toThrow("state");
      state = lost ? "" : "stopped";
      writeFileSync(path, "wrong");
      await expect(cold()).rejects.toThrow("Invalid machine checkpoint");
      expect(calls).toEqual(["checkpoint", "stop", "update"]);
      writeFileSync(path, "image");
      await expect(cold()).rejects.toThrow("busy");
      expect(store.read(tag)?.status).toBe("checkpointed");
      failStart = false;
      await cold();
      expect(calls.slice(3)).toEqual([...(lost ? [] : ["rm"]), "create", "start", "start"]);
      expect(state).toBe("running");
      expect(labels.project).toBe("shared");
      expect(store.all()).toEqual([]);
    } finally {
      rmSync(dir, { recursive: true });
    }
  });

test("dedicated session-only machine reports disk alone and restarts after a cold open", async () => {
  const dir = mkdtempSync(join(homedir(), "machine-test-"));
  const machine = { name: "hexu-private", owner: "owner", branchable: false, overlay: "retained" };
  const api = client();
  const ref = api.agents.ref(tag);
  const { agent } = (await ref.refresh())!;
  agent.metadata = { "agent-freeze": { machine } };
  let state = "running";
  let owner = tag;
  const host = new Native(async (command, args) => {
    if (args[0] === "scan") return JSON.stringify({ trees: {}, group: false, boot: state });
    if (command === "smolvm") {
      if (args[1] === "ls")
        return JSON.stringify([{ ...machine, state, labels: { "hexu-ui": "owner", "hexu-agent-id": owner } }]);
      if (args[1] === "stop") state = "stopped";
      else if (args[1] === "start") state = "running";
      else throw Error("Unexpected machine operation");
    }
    return "";
  }, "linux");
  try {
    const service = new Service(new Store(dir), host);
    const caps = await service.capabilities(tag, api);
    expect(caps.memory).toBeNull();
    expect(caps.engines?.map((e) => e.detail)).toEqual(["microvm-durable-session"]);
    expect((await service.dashboard(api, tag)).active[0].canPause).toBe(false);
    await expect(service.freeze(api, tag, "suspend")).rejects.toThrow("branchable");
    const saved = await service.freeze(api, tag, "checkpoint");
    expect(saved.kind).toBe("microvm-durable-session");
    expect(state).toBe("stopped");
    const cold = new Service(new Store(dir), host);
    expect(cold.store.read(tag)?.machine?.overlay).toBe("retained");
    owner = "other";
    await expect(cold.resume(api, tag)).rejects.toThrow("ownership");
    expect(state).toBe("stopped");
    owner = tag;
    await cold.resume(api, tag);
    expect(state).toBe("running");
    expect(cold.store.all()).toEqual([]);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("real tree pauses, rejects recycled identity, resumes and finishes", async () => {
  const dir = mkdtempSync(join(tmpdir(), "freeze-"));
  const fixtureFile = join(dir, "worker.cjs");
  writeFileSync(
    fixtureFile,
    `
    const fs = require("node:fs");
    const { join } = require("node:path");
    const name = process.argv[2];
    if (!process.env.HEXU_AGENT_ID) process.exit(2);
    if (name === "parent" && process.env.TEST_CGROUP) fs.writeFileSync(process.env.TEST_CGROUP + "/cgroup.procs", String(process.pid));
    const children = name === "parent" ? ["a", "b", "c"] : name.length === 1 ? [name + "-leaf"] : [];
    for (const next of children) {
      const child = require("node:child_process").spawn(process.execPath, [__filename, next], { stdio: "ignore" });
      child.once("close", code => { if (code !== 0) process.exitCode = 1; });
    }
    const watchdog = setTimeout(() => process.exit(1), 45000);
    const timer = setInterval(() => {
      if (fs.existsSync(join(__dirname, "done"))) {
        clearInterval(timer);
        clearTimeout(watchdog);
        return;
      }
      fs.appendFileSync(join(__dirname, name), String(process.pid) + " " + process.cpuUsage().user + "\\n");
    }, 25);
  `
  );
  const worker = spawn("node", [fixtureFile, "parent"], {
    stdio: "ignore",
    env: { ...process.env, HEXU_AGENT_ID: tag, PASEO_AGENT_ID: tag },
  });
  // Each parent stays alive until its children close.
  const closed = once(worker, "close");
  const store = new Store(join(dir, "data"));
  const service = new Service(store);
  const files = ["parent", "a", "b", "c", "a-leaf", "b-leaf", "c-leaf"].map((n) => join(dir, n));
  const counts = () => files.map((f) => readFileSync(f, "utf8").trim().split("\n").length);
  try {
    expect(() => store.path("../unsafe")).toThrow();
    await expect(service.freeze(client(), tag, "auto", false, undefined, tag)).rejects.toThrow("yourself");
    await until(() => files.every((f) => existsSync(f)), 15000);
    console.log("discovered", await native.command(exe, ["inspect", tag]));
    const frozen = await service.freeze(client(), tag, "auto", process.platform === "win32");
    expect(frozen.treePids.length).toBe(7);
    const record = store.read(tag)!;
    const stale = structuredClone(record.tree!);
    stale.members[1].born = "0";
    await expect(native.command(exe, ["resume", tag, JSON.stringify(stale)])).rejects.toThrow();
    const ticks = () =>
      frozen.treePids.map((pid) => {
        const stat = readFileSync("/proc/" + pid + "/stat", "utf8").split(" ");
        return Number(stat[13]) + Number(stat[14]);
      });
    const before = counts();
    if (process.env.TEST_CGROUP) console.log(readFileSync(process.env.TEST_CGROUP + "/cgroup.events", "utf8"));
    const sample = async () =>
      process.platform === "linux" ? ticks() : JSON.parse(await native.command(exe, ["cpu", tag]));
    const cpu = await sample();
    await wait(450);
    expect(counts()).toEqual(before);
    expect(await sample()).toEqual(cpu);
    const reopened = new Service(new Store(store.root + "/.."));
    await reopened.resume(client(), tag);
    await until(() => counts().every((n, i) => n > before[i]));
    console.log(frozen.driver, frozen.engine, frozen.treePids, "paused", before, "ticks", cpu, "resumed", counts());
    if (process.env.TEST_CGROUP) expect(frozen.engine).toBe("cgroup.freeze");
  } finally {
    if (store.read(tag)?.status === "frozen") await service.resume(client(), tag);
    writeFileSync(join(dir, "done"), "1");
    await closed;
    rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  }
  expect(worker.exitCode).toBe(0);
}, 60000);

test("provider session survives restart and failed reload", async () => {
  const dir = mkdtempSync(join(homedir(), "session-test-"));
  const api = client();
  let running = true;
  const fake = new Native(async (_, args) => {
    if (args[0] === "terminate") running = false;
    return JSON.stringify({
      trees: running ? { [tag]: fixture } : {},
      boot: running ? "old" : "new",
      group: false,
    });
  });
  const store = new Store(dir);
  const saved = await new Service(store, fake).freeze(api, tag, "checkpoint");
  expect(saved.kind).toBe("durable-session");
  expect(running).toBe(false);
  const cold = new Service(new Store(dir), fake);
  await expect(
    cold.resume(
      client(() => {
        throw Error("offline");
      }),
      tag
    )
  ).rejects.toThrow("offline");
  expect(store.read(tag)?.status).toBe("checkpointed");
  let restored = false;
  await cold.resume(
    client(() => {
      restored = true;
    }),
    tag
  );
  expect(restored).toBe(true);
  expect(store.all()).toEqual([]);
  rmSync(dir, { recursive: true });
});

if (process.env.TEST_CRIU)
  test("isolated CRIU image preserves seven processes, bidirectional pipes, files and memory", async () => {
    const dir = mkdtempSync(join(homedir(), "criu-test-"));
    const store = new Store(join(dir, "data"));
    const service = new Service(store);
    const tree = resolve("server/target/debug/tree");
    const files = Array.from({ length: 7 }, (_, i) => join(dir, "tick" + i));
    const last = () => files.map((f) => readFileSync(f, "utf8").trim().split("\n").at(-1)!.split(" ").map(Number));
    const worker = spawn(exe, ["launch", tree], {
      cwd: dir,
      stdio: "ignore",
      env: { ...process.env, HEXU_AGENT_ID: tag },
    });
    await until(() => files.every((f) => existsSync(f)));
    await wait(400);
    const saved = await service.freeze(client(), tag, "checkpoint", false, "criu-image");
    expect(saved.treePids).toHaveLength(7);
    await until(() => saved.treePids.every((p) => !existsSync("/proc/" + p)));
    const before = last();
    console.log("dumped", before, "bytes", saved.size, "gone", saved.treePids);
    await until(() => worker.exitCode !== null || worker.signalCode !== null);
    expect(last()).toEqual(before);
    // A retry must ignore the previous log and wait even if CRIU takes
    // longer than three seconds to start restoring descendants.
    writeFileSync(join(store.path(tag), "restore.log"), "Restore finished successfully. Tasks resumed.\n");
    const path = process.env.PATH!;
    writeFileSync(join(dir, "criu"), '#!/bin/sh\nPATH=${PATH#*:}\nsleep 3.2\nexec criu "$@"\n', { mode: 0o700 });
    process.env.PATH = dir + ":" + path;
    try {
      await new Service(new Store(join(dir, "data"))).resume(client(), tag);
    } finally {
      process.env.PATH = path;
    }
    await until(() => last().every(([, n], i) => n > before[i][1] + 1));
    const after = last();
    console.log("restored", after);
    const restored = (await native.discoverTree()).trees[tag];
    await native.command(exe, ["terminate", tag, JSON.stringify(restored)]);
    expect(after.every(([pid, n, v], i) => pid === before[i][0] && n > before[i][1] && v === 17)).toBe(true);
    for (const [i, file] of files.entries()) {
      const lines = readFileSync(file, "utf8").trim().split("\n");
      expect(lines.every((line, j) => line === [before[i][0], j + 1, 17].join(" "))).toBe(true);
    }
    rmSync(dir, { recursive: true });
  }, 30000);
else console.log("CRIU not run. Set TEST_CRIU on an isolated Linux host.");

test("only isolated roots qualify for images and guest routing uses the owner's binding", async () => {
  const calls: string[][] = [];
  const host = new Native(async (command, args) => {
    calls.push([command, ...args]);
    return JSON.stringify({ trees: {}, boot: "boot", group: false });
  }, "win32");
  const guest = guestDriver(host, tag, { directory: "/shared", distro: "Test" });
  const caps = await guest.capabilities(await guest.discoverTree());
  expect(calls[0]).toEqual(["wsl.exe", "--distribution", "Test", "--exec", "hexu-agent-freeze", "scan"]);
  expect(caps.engines?.some((e) => e.driver === "wsl2-criu")).toBe(true);
  expect(diskKind(caps, fixture, false)).toBeNull();
  expect(diskKind(caps, fixture, true)).toBe("durable-session");
  expect(diskKind(caps, { ...fixture, image: true }, true)).toBe("criu-image");
  expect(
    diskKind(caps, { ...fixture, image: true }, false, undefined, {
      machine: { name: "hexu-test", owner: "owner", branchable: false },
      directory: "/images",
    })
  ).toBe("microvm-guest-criu");
  expect(() => guestDriver(host, tag, { directory: "/shared", distro: "--exec" })).toThrow();
});

test("incomplete memory journal recovers only the original stopped tree", () => {
  const scan = { trees: { [tag]: { ...fixture, stopped: true, group: "/group" } }, boot: "one", group: true };
  const r = { agentId: tag, tree: fixture, status: "preparing", mode: "suspend", boot: "one" } as Saved;
  expect(reconcile({ ...r, boot: "old" }, scan)).toBe(false);
  expect(reconcile(r, scan)).toBe(true);
  expect(r.status).toBe("frozen");
  expect(r.tree?.group).toBe("/group");
});

test("delete refuses a live tree and never follows a manifest path", async () => {
  const dir = mkdtempSync(join(tmpdir(), "delete-"));
  try {
    const store = new Store(dir);
    const service = new Service(store);
    const checkpointPath = store.prepare(tag, false);
    const r = { version: 1, agentId: tag, checkpointPath, status: "frozen" } as Saved;
    store.write(r);
    await expect(service.delete(tag)).rejects.toThrow();
    store.write({ ...r, status: "checkpointed", checkpointPath: dir });
    await expect(service.delete(tag)).rejects.toThrow();
    store.write({ ...r, status: "checkpointed" });
    await service.delete(tag);
    expect(existsSync(checkpointPath)).toBe(false);
    expect(existsSync(dir)).toBe(true);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test("session checkpoint exits a real process before reopening the saved handle", async () => {
  const dir = mkdtempSync(join(homedir(), "session-stop-"));
  const script = join(dir, "wait.cjs");
  writeFileSync(script, 'require("node:fs").writeFileSync(process.argv[2], "yes"); setTimeout(() => {}, 30000);');
  const ready = join(dir, "ready");
  const child = spawn("node", [script, ready], {
    stdio: "ignore",
    env: { ...process.env, HEXU_AGENT_ID: tag, PASEO_AGENT_ID: tag },
  });
  const closed = once(child, "close");
  try {
    await until(() => existsSync(ready), 15000);
    const store = new Store(join(dir, "data"));
    const saved = await new Service(store).freeze(client(), tag, "checkpoint", false, "durable-session");
    expect(saved.rootPid).toBe(child.pid);
    await until(() => child.exitCode !== null || child.signalCode !== null);
    expect((await native.discoverTree()).trees[tag]).toBeUndefined();
    expect(store.read(tag)?.session?.sessionId).toBe("session");
    let resumed = false;
    await new Service(store).resume(
      client(() => {
        resumed = true;
      }),
      tag
    );
    expect(resumed).toBe(true);
  } finally {
    if (child.exitCode === null && child.signalCode === null) child.kill();
    await closed;
    rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  }
}, 30000);
