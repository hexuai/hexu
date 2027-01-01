import { createHash } from "node:crypto";
import { lstat, mkdir, mkdtemp, readFile, rename, rm } from "node:fs/promises";
import { homedir } from "node:os";
import path from "node:path";
import { writePrivateBytes } from "./memory";

export function managerDataDir(hostId: string, home = process.env.HEXU_HOME || path.join(homedir(), ".hexu")) {
  if (!path.isAbsolute(home)) throw new Error("HEXU_HOME must be an absolute path");
  if (!hostId.trim()) throw new Error("Manager requires a stable server ID");
  // Server IDs can be overridden and can differ only in case on a case-insensitive filesystem.
  const scope = createHash("sha256").update(hostId).digest("hex");
  return path.join(home, "manager", "paseo", scope);
}

async function present(file: string, kind: "file" | "directory"): Promise<boolean> {
  const stat = await lstat(file).catch((error: NodeJS.ErrnoException) => {
    if (error.code === "ENOENT") return undefined;
    throw error;
  });
  if (!stat) return false;
  if (kind === "directory" ? stat.isDirectory() : stat.isFile()) return true;
  throw new Error(`Expected a regular ${kind} at ${file}`);
}

/** Publish both legacy files together. Once the directory exists it is authoritative, even if empty. */
export async function prepareManagerStorage(hostId: string, legacy: string, home?: string) {
  const dataDir = managerDataDir(hostId, home);
  const parent = path.dirname(dataDir);
  // HEXU_HOME may itself be a link. Manager-owned paths cannot redirect into sibling stores.
  for (const dir of [path.dirname(parent), parent]) {
    if (!(await present(dir, "directory"))) await mkdir(dir, { recursive: true, mode: 0o700 });
  }
  if (!(await present(dataDir, "directory"))) {
    const stage = await mkdtemp(path.join(parent, ".import-"));
    try {
      for (const name of ["state.json", "memory.json"]) {
        const source = path.join(legacy, name);
        if (await present(source, "file")) {
          await writePrivateBytes(stage, path.join(stage, name), await readFile(source, "utf8"));
        }
      }
      await rename(stage, dataDir);
    } catch (error) {
      await rm(stage, { recursive: true, force: true });
      throw error;
    }
  }
  for (const file of ["state.json", "memory.json"]) await present(path.join(dataDir, file), "file");
  await present(path.join(dataDir, "workspace"), "directory");
  // Keep the working directory of existing agents stable across upgrades.
  const previous = path.join(legacy, "manager");
  const agentDirectory = await present(previous, "directory") ? previous : path.join(dataDir, "workspace");
  return { dataDir, agentDirectory };
}
