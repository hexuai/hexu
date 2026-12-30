import { spawn, type ChildProcess } from "node:child_process";
import type { Load, MachineLoad } from "../shared/contracts";
import { maxMachines } from "../shared/contracts";
import { errorSummary, runningSession, stopping } from "./sortie";

/** The graphs show the last two minutes. A reading counts until it is `staleMs` old. */
export const timing = { slotMs: 4_000, slots: 30, staleMs: 10_000, idleMs: 15_000, retryMs: 10_000 };
const maxStreams = 24;

interface Reading extends MachineLoad {
  time: number;
  rxTotal: number;
  txTotal: number;
}
interface Stream {
  child: ChildProcess | null;
  readings: Reading[];
  wantedAt: number;
  endedAt: number;
  error: string;
}
const streams = new Map<string, Stream>();
let sweeper: ReturnType<typeof setInterval> | undefined;

/** Reads one JSON line of `sortie stats`. The traffic rates need the reading before it. */
export function readingOf(line: string, time: number, before?: Reading): Reading | null {
  let value: Record<string, unknown>;
  try {
    value = JSON.parse(line);
  } catch {
    return null;
  }
  const number = (key: string) => {
    const field = value?.[key];
    return typeof field === "number" && Number.isFinite(field) && field >= 0 ? field : NaN;
  };
  const reading = {
    id: typeof value?.id === "string" ? value.id : "",
    time,
    cpu: Math.min(100, number("cpu_percent")),
    memoryUsed: number("memory_used_kib") * 1024,
    memoryTotal: (number("memory_total_kib") || NaN) * 1024,
    diskUsed: number("disk_used_kib") * 1024,
    diskTotal: number("disk_total_kib") * 1024,
    rxTotal: number("rx_bytes"),
    txTotal: number("tx_bytes"),
    received: 0,
    sent: 0,
  };
  if (Object.values(reading).some(Number.isNaN)) return null;
  const seconds = before ? (time - before.time) / 1000 : 0;
  if (before && seconds > 0) {
    // The counters start again when a machine restarts.
    reading.received = Math.max(0, reading.rxTotal - before.rxTotal) / seconds;
    reading.sent = Math.max(0, reading.txTotal - before.txTotal) / seconds;
  }
  return reading;
}

function percent(used: number, total: number) {
  return total > 0 ? Math.min(100, (used / total) * 100) : 0;
}

/** Combines the readings of the machines: the mean CPU use, and the sums of everything else. */
export function loadOf(histories: Reading[][], now: number): Load {
  const latestAt = (readings: Reading[], time: number) => {
    const reading = readings.findLast((entry) => entry.time <= time);
    return reading && time - reading.time <= timing.staleMs ? reading : undefined;
  };
  const machines = histories.flatMap((readings) => latestAt(readings, now) ?? []);
  const history = machines.map(({ id }) => ({
    id, cpu: [] as (number | null)[], memory: [] as (number | null)[],
  }));
  const series: Load["series"] = { cpu: [], memory: [], disk: [], network: [] };
  // Slots start at multiples of their length, so a bar keeps its value while it moves to the left.
  const lastSlot = Math.floor(now / timing.slotMs);
  for (let slot = lastSlot - timing.slots + 1; slot <= lastSlot; slot += 1) {
    const time = Math.min(now, (slot + 1) * timing.slotMs - 1);
    const present = histories.flatMap((readings) => latestAt(readings, time) ?? []);
    const sum = (key: Exclude<keyof MachineLoad, "id">) =>
      present.reduce((total, reading) => total + reading[key], 0);
    for (const row of history) {
      const sample = present.find((reading) => reading.id === row.id);
      row.cpu.push(sample?.cpu ?? null);
      row.memory.push(sample ? percent(sample.memoryUsed, sample.memoryTotal) : null);
    }
    const known = present.length > 0;
    series.cpu.push(known ? sum("cpu") / present.length : null);
    series.memory.push(known ? percent(sum("memoryUsed"), sum("memoryTotal")) : null);
    series.disk.push(known ? percent(sum("diskUsed"), sum("diskTotal")) : null);
    series.network.push(known ? sum("received") + sum("sent") : null);
  }
  return {
    history,
    machines: machines.map(({ time: _time, rxTotal: _rx, txTotal: _tx, ...machine }) => machine),
    series,
  };
}

function start(id: string, stream: Stream) {
  const child = spawn("sortie", ["-o", "json", "stats", id], {
    stdio: ["ignore", "pipe", "pipe"],
    signal: stopping.signal,
  });
  stream.child = child;
  let buffer = "";
  let stderr = "";
  child.stdout.setEncoding("utf8").on("data", (chunk: string) => {
    const lines = (buffer + chunk).split("\n");
    buffer = lines.pop()!.slice(-4096);
    for (const line of lines) {
      const reading = readingOf(line, Date.now(), stream.readings.at(-1));
      if (!reading || reading.id !== id) continue;
      stream.error = "";
      stream.readings.push(reading);
      const oldest = Date.now() - timing.slotMs * timing.slots - timing.staleMs;
      while (stream.readings.length > 256 || stream.readings[0].time < oldest) stream.readings.shift();
    }
  });
  child.stderr.setEncoding("utf8").on("data", (chunk: string) => {
    stderr = (stderr + chunk).slice(-4096);
  });
  const ended = () => {
    if (stream.child !== child) return;
    stream.child = null;
    stream.endedAt = Date.now();
    stream.error = errorSummary(stderr) || "Sortie could not read this machine.";
  };
  child.on("error", ended).on("close", ended);
}

/** Ends the streams that no panel has asked for lately. */
function sweep() {
  for (const [id, stream] of streams) {
    if (Date.now() - stream.wantedAt < timing.idleMs) continue;
    streams.delete(id);
    stream.child?.kill();
  }
  if (streams.size) return;
  clearInterval(sweeper);
  sweeper = undefined;
}

/**
 * Returns the load of running sessions, and keeps one `sortie stats` stream for each of them while a
 * panel keeps asking. A stream wakes a sleeping machine, so clients ask only after the user agreed.
 */
export async function readLoad({ ids }: { ids: string[] }) {
  const now = Date.now();
  const wanted = [...new Set(ids)].filter(runningSession).slice(0, maxMachines);
  const errors: { id: string; message: string }[] = [];
  for (const id of wanted) {
    let stream = streams.get(id);
    if (!stream) {
      if (streams.size >= maxStreams) {
        errors.push({ id, message: "Too many machines are measured at once." });
        continue;
      }
      stream = { child: null, readings: [], wantedAt: now, endedAt: 0, error: "" };
      streams.set(id, stream);
    }
    stream.wantedAt = now;
    if (!stream.child && now - stream.endedAt >= timing.retryMs) start(id, stream);
    if (stream.error) errors.push({ id, message: stream.error });
  }
  if (streams.size && !sweeper) sweeper = setInterval(sweep, Math.min(5_000, timing.idleMs));
  return { ...loadOf(wanted.map((id) => streams.get(id)?.readings ?? []), now), errors };
}
