// Changes to files that a crash or a power cut must not leave half done.
import { closeSync, fsyncSync, openSync, readdirSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";

/** Waits until a file is on disk. */
export function flushFile(path: string): void {
  const file = openSync(path, process.platform === "win32" ? "r+" : "r"); // Windows flushes only what is open for writing
  try {
    fsyncSync(file);
  } finally {
    closeSync(file);
  }
}

/** Replaces a file in one step. A failure leaves the old one. */
export function replaceFile(path: string, content: string): void {
  const draft = `${path}.${process.pid}`;
  try {
    writeFileSync(draft, content);
    flushFile(draft);
    renameSync(draft, path);
  } catch (error) {
    rmSync(draft, { force: true });
    throw error;
  }
}

/** Points a link at `target` in one step, so that the command is never missing. */
export function replaceLink(target: string, path: string): void {
  const draft = `${path}.${process.pid}`;
  rmSync(draft, { force: true });
  symlinkSync(target, draft);
  renameSync(draft, path);
}

/** Waits until the files of a folder are on disk. */
export function flushTree(folder: string): void {
  for (const entry of readdirSync(folder, { withFileTypes: true })) {
    const path = join(folder, entry.name);
    if (entry.isDirectory()) flushTree(path);
    else if (entry.isFile()) flushFile(path);
  }
}
