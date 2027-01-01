import {
  chmodSync,
  closeSync,
  existsSync,
  fsyncSync,
  lstatSync,
  mkdirSync,
  openSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  statfsSync,
  writeFileSync,
} from "node:fs";
import { join } from "node:path";
import type { Entry } from "../shared/types";
import type { Binding, Folder, Guest, Tree } from "./drivers";

export interface Session {
  provider: string;
  sessionId: string;
  nativeHandle?: string;
  cwd: string;
  model: string | null;
  effort: string | null;
  env: Record<string, string>;
}
export interface Saved extends Entry {
  version: 1 | 2;
  boot: string;
  tree?: Tree;
  session?: Session;
  machine?: Binding;
  snapshot?: { sha256: string; labels: Record<string, string>; createdAt: number; folders: Folder[] };
  guest?: Guest;
  checkpointPath: string;
}
export function summary(r: Saved): Entry {
  const { version, boot, tree, session, machine, snapshot, guest, checkpointPath, ...entry } = r;
  return entry;
}
function directory(path: string) {
  mkdirSync(path, { recursive: true, mode: 0o700 });
  const stat = lstatSync(path);
  if (!stat.isDirectory() || (process.getuid && stat.uid !== process.getuid()))
    throw Error("Unsafe state directory");
  if (process.platform !== "win32") chmodSync(path, 0o700);
}
function flush(dir: string) {
  if (process.platform === "win32") return;
  const fd = openSync(dir, "r");
  try {
    fsyncSync(fd);
  } finally {
    closeSync(fd);
  }
}
export class Store {
  root: string;
  constructor(data: string) {
    directory(data);
    this.root = join(data, "checkpoints");
    directory(this.root);
    flush(data);
  }
  path(id: string) {
    if (!/^[a-zA-Z0-9_-]{1,128}$/.test(id)) throw Error("Invalid agent ID");
    return join(this.root, id);
  }
  guest(id: string): Guest | undefined {
    const file = join(this.root, "..", "guests.json");
    if (!existsSync(file)) return;
    if (!lstatSync(file).isFile()) throw Error("Invalid guest mapping");
    const guests = JSON.parse(readFileSync(file, "utf8"));
    if (Object.hasOwn(guests, id)) return guests[id];
  }
  prepare(id: string, disk: boolean) {
    const path = this.path(id);
    if (
      disk &&
      process.platform === "linux" &&
      (path.startsWith("/tmp/") || [0x01021994, 0x858458f6].includes(statfsSync(this.root).type))
    )
      throw Error("Use persistent storage for checkpoints");
    mkdirSync(path, { mode: 0o700 });
    flush(this.root);
    return path;
  }
  write(r: Saved) {
    const path = this.path(r.agentId);
    directory(path);
    const tmp = join(path, "manifest-" + process.pid + "-" + Date.now());
    const fd = openSync(tmp, "wx", 0o600);
    try {
      writeFileSync(fd, JSON.stringify(r));
      fsyncSync(fd);
    } finally {
      closeSync(fd);
    }
    renameSync(tmp, join(path, "manifest.json"));
    flush(path);
  }
  read(id: string): Saved | undefined {
    const path = this.path(id);
    if (!existsSync(path)) return;
    directory(path);
    const file = join(path, "manifest.json");
    if (!lstatSync(file).isFile()) throw Error("Invalid checkpoint");
    const r = JSON.parse(readFileSync(file, "utf8")) as Saved;
    if ((r.version !== 1 && r.version !== 2) || r.agentId !== id || r.checkpointPath !== path)
      throw Error("Unknown checkpoint");
    return r;
  }
  all() {
    return readdirSync(this.root)
      .filter((id) => !id.startsWith("."))
      .map((id) => this.read(id)!);
  }
  remove(id: string) {
    const path = this.path(id);
    const trash = join(this.root, "." + id + "-" + Date.now());
    renameSync(path, trash);
    flush(this.root);
    rmSync(trash, { recursive: true });
  }
  syncImages(id: string) {
    const path = this.path(id);
    let size = 0;
    for (const name of readdirSync(path)) {
      const file = join(path, name);
      const stat = lstatSync(file);
      if (!stat.isFile()) throw Error("Invalid checkpoint file");
      if (name !== "manifest.json") flush(file);
      size += stat.size;
    }
    flush(path);
    return size;
  }
}
