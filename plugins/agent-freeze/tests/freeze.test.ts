import { expect, test } from "bun:test";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { diskKind, hostDriver, Microvm, Native, sameTree, type Tree } from "../server/drivers";
import { manager, reconcile, Service } from "../server/service";
import { Store, type Saved } from "../server/store";

const exe = resolve("server/target/debug/hexu-agent-freeze" + (process.platform === "win32" ? ".exe" : ""));
process.env.HEXU_FREEZE_HELPER = exe;
const tag = "fixture-" + process.pid;
const native = new Native();
const wait = (time: number) => new Promise(r => setTimeout(r, time));
const fixture: Tree = { members: [{ pid: 42, parent: 2, name: "fixture", born: "1" }], image: false, group: null };
function client(onReload = () => {}) {
  const agent = { id: tag, provider: "fixture", cwd: ".", persistence: { sessionId: "session" }, workspaceId: "work" };
  return { agents: { ref: () => ({ refresh: async () => ({ agent }), reload: async () => { onReload(); return { agent }; } }) } } as any;
}
async function until(check: () => boolean) {
  for (let i = 0; i < 100; i++) { if (check()) return; await wait(50); }
  throw Error("Timed out waiting for fixture");
}

test("dispatch and reboot reconciliation", () => {
  expect(["linux","darwin","win32","other"].map(hostDriver)).toEqual(["linux-cgroup","macos-posix","windows-win32",null]);
  expect(sameTree(fixture, { ...fixture, members: [{ ...fixture.members[0], born: "2" }] })).toBe(false);
  const scan = { trees: {}, group: false, boot: "new" };
  const record = { mode: "suspend", status: "frozen", boot: "old" } as Saved;
  expect(reconcile(record, scan)).toBe(true);
  expect(record.status).toBe("stale");
  expect(reconcile({ ...record, mode: "checkpoint", status: "checkpointed" }, scan)).toBe(false);
  expect(manager({ labels: { role: "manager" } })).toBe(true);
  expect(manager({ labels: {}, metadata: { "paseo-manager": { role: "manager" } } })).toBe(true);
});

test("dedicated VM snapshot, resume and foreign owner refusal", async () => {
  let state = "running";
  const calls: string[] = [];
  const binding = { name: "hexu-test", owner: "owner", branchable: true };
  const vm = new Microvm(new Native(async (_, args) => {
    if (args[1] === "ls") return JSON.stringify([{ ...binding, state, labels: { "hexu-ui": "owner", "hexu-agent-id": tag } }]);
    calls.push(args[1]);
    if (args[1] === "pause") state = "paused";
    if (args[1] === "resume") state = "running";
    return "";
  }), binding);
  const r = { agentId: tag, checkpointPath: ".", kind: "microvm-snapshot" } as Saved;
  await expect(vm.check("other", "running")).rejects.toThrow();
  await vm.suspendDisk(r);
  await vm.resumeDisk(r);
  expect(calls).toEqual(["checkpoint","pause","resume"]);
});

test("real tree pauses, rejects recycled identity, resumes and finishes", async () => {
  const dir = mkdtempSync(join(tmpdir(), "freeze-"));
  const fixtureFile = join(dir, "worker.cjs");
  writeFileSync(fixtureFile, `
    const fs = require("node:fs");
    const name = process.argv[2];
    if (!process.env.HEXU_AGENT_ID) process.exit(2);
    if (name === "parent" && process.env.TEST_CGROUP) fs.writeFileSync(process.env.TEST_CGROUP + "/cgroup.procs", String(process.pid));
    if (name === "parent") require("node:child_process").spawn(process.execPath,[__filename,"child"],{stdio:"ignore"});
    setInterval(() => {
      if (fs.existsSync("done")) process.exit(0);
      fs.appendFileSync(name, String(process.pid) + " " + process.cpuUsage().user + "\\n");
    }, 25);
    setTimeout(() => process.exit(1), 30000);
  `);
  const worker = spawn("node", [fixtureFile, "parent"], { cwd: dir, stdio: "ignore",
    env: { ...process.env, HEXU_AGENT_ID: tag, PASEO_AGENT_ID: tag } });
  const store = new Store(join(dir, "data"));
  const service = new Service(store);
  const files = ["parent","child"].map(n => join(dir,n));
  const counts = () => files.map(f => readFileSync(f, "utf8").trim().split("\n").length);
  try {
    expect(() => store.path("../unsafe")).toThrow();
    await expect(service.freeze(client(), tag, "auto", false, undefined, tag)).rejects.toThrow("yourself");
    await until(() => files.every(f => existsSync(f)));
    console.log("discovered",await native.command(exe, ["inspect", tag]));
    const frozen = await service.freeze(client(), tag, "auto", process.platform === "win32");
    expect(frozen.treePids.length).toBe(2);
    const record = store.read(tag)!;
    const stale = structuredClone(record.tree!);
    stale.members[1].born = "0";
    await expect(native.command(exe, ["resume", tag, JSON.stringify(stale)])).rejects.toThrow();
    const ticks = () => frozen.treePids.map(pid => {
      const stat = readFileSync("/proc/" + pid + "/stat", "utf8").split(" ");
      return Number(stat[13]) + Number(stat[14]);
    });
    const before = counts();
    if (process.env.TEST_CGROUP) console.log(readFileSync(process.env.TEST_CGROUP + "/cgroup.events","utf8"));
    const cpu = process.platform === "linux" ? ticks() : [];
    await wait(450);
    expect(counts()).toEqual(before);
    if (process.platform === "linux") expect(ticks()).toEqual(cpu);
    const reopened = new Service(new Store(store.root + "/.."));
    await reopened.resume(client(), tag);
    await until(() => counts().every((n,i) => n > before[i]));
    console.log(frozen.driver, frozen.engine, frozen.treePids, "paused", before, "ticks", cpu, "resumed", counts());
    if (process.env.TEST_CGROUP) expect(frozen.engine).toBe("cgroup.freeze");
    writeFileSync(join(dir, "done"), "1");
    await until(() => worker.exitCode === 0);
  } finally {
    if (store.read(tag)?.status === "frozen") await service.resume(client(),tag);
    writeFileSync(join(dir,"done"),"1");
    await wait(200);
    rmSync(dir,{recursive:true, force:true});
  }
}, 30000);

test("provider session survives restart and failed reload", async () => {
  const dir = mkdtempSync(join(homedir(), "session-test-"));
  const api = client();
  let running = true;
  const fake = new Native(async (_, args) => {
    if (args[0] === "terminate") running = false;
    return JSON.stringify({ trees: running ? { [tag]: fixture } : {}, boot: running ? "old" : "new", group: false });
  });
  const store = new Store(dir);
  const saved = await new Service(store, fake).freeze(api, tag, "checkpoint");
  expect(saved.kind).toBe("durable-session");
  expect(running).toBe(false);
  const cold = new Service(new Store(dir), fake);
  await expect(cold.resume(client(() => { throw Error("offline"); }),tag)).rejects.toThrow("offline");
  expect(store.read(tag)?.status).toBe("checkpointed");
  let restored = false;
  await cold.resume(client(() => { restored = true; }),tag);
  expect(restored).toBe(true);
  expect(store.all()).toEqual([]);
  rmSync(dir, {recursive:true});
});

if (process.env.TEST_CRIU) test("isolated CRIU image preserves a pipe, counters, files and memory", async () => {
  const dir = mkdtempSync(join(homedir(), "criu-test-"));
  const store = new Store(join(dir,"data"));
  const service = new Service(store);
  const tree = resolve("server/target/debug/tree");
  const files = ["parent","child"].map(n => join(dir,n));
  const last = () => files.map(f => readFileSync(f,"utf8").trim().split("\n").at(-1)!.split(" ").map(Number));
  const worker = spawn(exe, ["launch", tree], { cwd:dir, stdio:"ignore", env: { ...process.env, HEXU_AGENT_ID: tag } });
  await until(() => files.every(f => existsSync(f)));
  await wait(400);
  const before = last();
  const saved = await service.freeze(client(),tag,"checkpoint",false,"criu-image");
  await until(() => saved.treePids.every(p => !existsSync("/proc/"+p)));
  console.log("dumped", before, "bytes", saved.size, "gone", saved.treePids);
  await until(() => worker.exitCode !== null || worker.signalCode !== null);
  await new Service(new Store(join(dir,"data"))).resume(client(),tag);
  const after = last();
  console.log("restored", after);
  const restored = (await native.discoverTree()).trees[tag];
  await native.command(exe, ["terminate",tag,JSON.stringify(restored)]);
  expect(after.every(([pid,n,v],i) => pid === before[i][0] && n > before[i][1] && v === 17)).toBe(true);
  rmSync(dir,{recursive:true});
},30000);
else console.log("CRIU not run. Set TEST_CRIU on an isolated Linux host.");
