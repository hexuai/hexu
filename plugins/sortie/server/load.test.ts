import { afterAll, afterEach, beforeEach, expect, test } from "bun:test";
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { loadOf, readingOf, readLoad, timing } from "./load";
import { managerLimits, openManager } from "./manager";
import { loadSessions } from "./sortie";

const dir = mkdtempSync(path.join(tmpdir(), "sortie-load-"));
const originalPath = process.env.PATH;
const defaults = { ...timing };
const id = "20260101-123456";
const other = "20260101-123457";
const stopped = "20260101-123458";
const log = path.join(dir, "log");

function fake(body: string) {
  const file = path.join(dir, "sortie");
  writeFileSync(
    file,
    `#!${process.execPath}
const args = process.argv.slice(2);
const fs = require("node:fs");
const note = (text) => fs.appendFileSync(${JSON.stringify(log)}, text + "\\n");
process.on("SIGTERM", () => { note("end " + args.at(-1)); process.exit(0); });
if (args.includes("ls")) {
  process.stdout.write(JSON.stringify({ items: [
    { id: "${id}", machine: "running" }, { id: "${other}", machine: "running" }, { id: "${stopped}", machine: "stopped" },
  ] }));
} else { note("start " + args.join(" ")); ${body} }
`
  );
  chmodSync(file, 0o755);
}
const line = (cpu: number, rx = 0, tx = 0, machine = id) =>
  JSON.stringify({
    id: machine, cpu_percent: cpu, memory_used_kib: 1, memory_total_kib: 4,
    disk_used_kib: 1, disk_total_kib: 2, rx_bytes: rx, tx_bytes: tx,
  });
const notes = () => (existsSync(log) ? readFileSync(log, "utf8").trim().split("\n") : []);
async function until(done: () => boolean | Promise<boolean>) {
  for (let tries = 0; tries < 400; tries += 1) {
    if (await done()) return;
    await Bun.sleep(10);
  }
  throw new Error("Timed out");
}

beforeEach(() => {
  Object.assign(timing, defaults);
  process.env.PATH = `${dir}:${originalPath}`;
  rmSync(log, { force: true });
});
afterEach(async () => {
  // Every stream has to end before the next test uses the same IDs.
  timing.idleMs = 0;
  await until(() => notes().filter((l) => l.startsWith("start -o json stats")).length === notes().filter((l) => l.startsWith("end")).length);
});
afterAll(() => {
  process.env.PATH = originalPath;
  rmSync(dir, { recursive: true });
});

test("reads a sample and turns the traffic counters into rates", () => {
  const first = readingOf(line(150, 1000, 500), 1000)!;
  expect(first).toMatchObject({ cpu: 100, memoryUsed: 1024, memoryTotal: 4096, received: 0, sent: 0 });
  expect(readingOf(line(5, 3000, 600), 3000, first)).toMatchObject({ received: 1000, sent: 50 });
  expect(readingOf(line(5, 10, 10), 3000, first)).toMatchObject({ received: 0, sent: 0 });
  for (const bad of ["", "null", "{}", '{"id":"x","cpu_percent":"5"}', line(-1), line(5).replace('"memory_total_kib":4', '"memory_total_kib":0')])
    expect(readingOf(bad, 0)).toBeNull();
});

test("combines machines and leaves gaps where nothing was read", () => {
  const now = 1_000 * timing.slotMs - 1;
  const at = (cpu: number, age: number, machine: string) => readingOf(line(cpu, 0, 0, machine), now - age)!;
  const { machines, series, history } = loadOf(
    [[at(10, 9_000, id), at(20, 0, id)], [at(60, 0, other)], [at(90, 60_000, stopped)], []],
    now
  );
  expect(machines.map(({ id, cpu }) => [id, cpu])).toEqual([[id, 20], [other, 60]]);
  expect(history?.[0].cpu.slice(-3)).toEqual([10, 10, 20]);
  expect(history?.[1].cpu.slice(-2)).toEqual([null, 60]);
  expect(history?.[0].memory).toHaveLength(timing.slots);
  expect(series.cpu).toHaveLength(timing.slots);
  expect(series.cpu.slice(-3)).toEqual([10, 10, 40]);
  expect(series.memory.at(-1)).toBe(25);
  expect(series.disk.at(-1)).toBe(50);
  expect(series.cpu[0]).toBeNull();
  expect(series.cpu.filter((point) => point === 90).length).toBeGreaterThan(0);
});

test("streams only listed running machines, once each, until nobody asks", async () => {
  fake(`console.log(${JSON.stringify(line(42))}.replace("${id}", args.at(-1))); setInterval(() => {}, 1000);`);
  await loadSessions({ job: 0 });
  timing.idleMs = 200;
  const ids = [id, id, other, stopped, "20260909-123456", "--help"];
  await until(async () => (await readLoad({ ids })).machines.length === 2);
  await readLoad({ ids });
  expect(notes().sort()).toEqual([`start -o json stats ${id}`, `start -o json stats ${other}`]);
  await until(() => notes().filter((l) => l.startsWith("end")).length === 2);
}, 15_000);

test("reports a machine that cannot be read and waits before it tries again", async () => {
  fake(`console.error('{"error":{"message":"machine unreachable"}}'); note("end"); process.exit(1);`);
  await loadSessions({ job: 0 });
  await until(async () => (await readLoad({ ids: [id] })).errors.length === 1);
  expect((await readLoad({ ids: [id] })).errors).toEqual([{ id, message: "machine unreachable" }]);
  expect(notes()).toHaveLength(2);
}, 15_000);

test("starts Sortie Manager once, without opening a browser, and starts it again after it ends", async () => {
  const quit = path.join(dir, "quit");
  rmSync(quit, { force: true });
  fake(`
    const opened = require("node:child_process").spawnSync("xdg-open", ["http://private"]);
    note("xdg-open " + opened.status);
    setTimeout(() => console.log("open http://127.0.0.1:" + process.env.SORTIE_MANAGER_PORT + "/login#to-ken_1"), 100);
    setInterval(() => { if (fs.existsSync(${JSON.stringify(quit)})) process.exit(1); }, 5);`);
  managerLimits.waitMs = 1;
  expect(await openManager()).toEqual({ pending: true, url: "", error: null });
  managerLimits.waitMs = 10_000;
  const [one, two] = await Promise.all([openManager(), openManager()]);
  expect(one.url).toMatch(/^http:\/\/127\.0\.0\.1:\d+\/login#to-ken_1$/);
  expect(two).toEqual(one);
  expect(notes()).toEqual(["start manager", "xdg-open 1"]);
  writeFileSync(quit, "");
  fake(`console.error("sortie: install Bun"); process.exit(1);`);
  await until(async () => (await openManager()).url === "");
  expect((await openManager()).error).toEqual({ summary: "Sortie Manager could not start.", details: "sortie: install Bun" });
}, 15_000);

test("rejects a different Manager port and keeps sign-in links out of errors", async () => {
  fake(`
    console.log("open http://127.0.0.1:0/login#private");
    console.error("open http://127.0.0.1:0/login#private");
    process.exit(1);
  `);
  const result = await openManager();
  expect(result.url).toBe("");
  expect(result.error?.details).toBe("");
});
