import { constants } from "node:fs";
import { open } from "node:fs/promises";
import { homedir } from "node:os";
import path from "node:path";

// Sortie's libvirt bridge saves the last hardware reading per session, even after it exits.
export async function savedMachines(): Promise<Record<string, unknown>> {
  const root = process.env.XDG_STATE_HOME?.trim() || path.join(homedir(), ".local", "state");
  if (!path.isAbsolute(root)) return {};
  try {
    const file = await open(path.join(root, "sortie", "libvirt", "machines.json"),
      constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
    try {
      const stat = await file.stat();
      if (!stat.isFile() || stat.size > 64 * 1024 * 1024) return {};
      const saved = JSON.parse(await file.readFile("utf8"));
      return saved && typeof saved === "object" ? saved : {};
    } finally {
      await file.close();
    }
  } catch {
    return {};
  }
}

// Match parseMachine in Sortie's internal/cli/libvirt.go. Never use saved counters for live status.
export function libvirtSpecs(raw: unknown) {
  if (typeof raw !== "string") return "";
  const lines = raw.split("\n");
  const counters = lines.slice(0, 6).join(" ").trim().split(/\s+/);
  if (lines.length < 6 || counters.length !== 8 || !counters.slice(1).every((s) => /^\d+$/.test(s)))
    return "";
  const cpus = Number(counters[2]);
  if (!cpus || cpus > 65536) return "";
  const capacity = (kib: string, label: string) =>
    Number(kib) > 0 ? (Number(kib) / 1048576).toFixed(1) + " GiB " + label : "";
  const disk = /^disk \d+ (\d+)$/m.exec(raw);
  const nic = /^nic ([\w.:-]+) /m.exec(raw);
  const ip = /^inet6? ([a-fA-F0-9:./]+)$/m.exec(raw);
  return [
    "Libvirt (saved)", cpus + " vCPU", capacity(counters[4], "RAM"),
    disk && capacity(disk[1], "disk"), nic?.[1], ip?.[1],
  ].filter(Boolean).join(" · ");
}
