// Changes to files that a crash or a power cut must not leave half done.
import {
  chmodSync,
  closeSync,
  fsyncSync,
  mkdirSync,
  openSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";
import { fail } from "./errors.ts";

const IS_WIN = process.platform === "win32";
let tempSeq = 0;

function nextDraft(path: string): string {
  tempSeq += 1;
  return `${path}.${process.pid}.${tempSeq}`;
}

/** Waits until a file is on disk. */
export function flushFile(path: string): void {
  const file = openSync(path, IS_WIN ? "r+" : "r"); // Windows flushes only what is open for writing
  try {
    fsyncSync(file);
  } finally {
    closeSync(file);
  }
}

/** Best-effort fsync of a directory entry update after rename or unlink. */
export function flushDir(dir: string): void {
  if (IS_WIN) return;
  let fd: number | undefined;
  try {
    fd = openSync(dir, "r");
    fsyncSync(fd);
  } catch {
    // Some virtual or read-only filesystems do not support directory fsync.
  } finally {
    if (fd !== undefined) {
      try {
        closeSync(fd);
      } catch {
        // Ignore close errors.
      }
    }
  }
}

/** Replaces a file in one step. A failure leaves the old one. */
export function replaceFile(path: string, content: string, mode?: number): void {
  const draft = nextDraft(path);
  try {
    writeFileSync(draft, content, mode !== undefined ? { flag: "wx", mode } : { flag: "wx" });
    if (!IS_WIN && mode !== undefined) chmodSync(draft, mode);
    flushFile(draft);
    renameSync(draft, path);
    flushDir(dirname(path));
  } catch (error) {
    rmSync(draft, { force: true });
    throw error;
  }
}

/** Points a link at `target` in one step, so that the command is never missing. */
export function replaceLink(target: string, path: string): void {
  const draft = nextDraft(path);
  rmSync(draft, { force: true });
  try {
    symlinkSync(target, draft);
    renameSync(draft, path);
    flushDir(dirname(path));
  } catch (error) {
    rmSync(draft, { force: true });
    throw error;
  }
}

/** Waits until the files of a folder are on disk. */
export function flushTree(folder: string): void {
  for (const entry of readdirSync(folder, { withFileTypes: true })) {
    const path = join(folder, entry.name);
    if (entry.isDirectory()) flushTree(path);
    else if (entry.isFile()) flushFile(path);
  }
  flushDir(folder);
}

export interface LockHandle {
  path: string;
  token: string;
  release: () => void;
}

export interface AcquireLockOptions {
  isRunning?: (pid: number) => boolean;
  emptyGraceMs?: number;
  staleRecoveryMs?: number;
  label?: string;
}

function defaultIsRunning(pid: number): boolean {
  if (!(pid > 0)) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return (error as { code?: string }).code === "EPERM";
  }
}

export function parseLockOwner(raw: string): number | null {
  const firstLine = raw.split(/\r?\n/, 1)[0]?.trim() ?? "";
  if (!/^\d+$/.test(firstLine)) return null;
  const pid = Number(firstLine);
  return Number.isSafeInteger(pid) && pid > 0 ? pid : null;
}

function isLockHeld(
  lockPath: string,
  raw: string,
  isRunning: (pid: number) => boolean,
  emptyGraceMs: number,
): { held: boolean; owner: number | null } {
  const owner = parseLockOwner(raw);
  if (owner !== null && isRunning(owner)) {
    return { held: true, owner };
  }
  if (raw.trim().length === 0) {
    try {
      const ageMs = Date.now() - statSync(lockPath).mtimeMs;
      if (ageMs >= 0 && ageMs < emptyGraceMs) {
        return { held: true, owner: null };
      }
    } catch {
      return { held: false, owner: null };
    }
  }
  return { held: false, owner };
}

/**
 * Acquires an advisory lock file safely across concurrent processes and crashes.
 * Recovers empty or dead-PID lock files behind an atomic mkdir recovery guard
 * and only unlinks the lock on release if it still holds this handle's token.
 */
export function acquireLockFile(lockPath: string, options: AcquireLockOptions = {}): LockHandle {
  const isRunning = options.isRunning ?? defaultIsRunning;
  const emptyGraceMs = options.emptyGraceMs ?? 2000;
  const staleRecoveryMs = options.staleRecoveryMs ?? 10000;
  const targetLabel = options.label ?? dirname(lockPath);
  const lockDir = dirname(lockPath);
  mkdirSync(lockDir, { recursive: true });
  tempSeq += 1;
  const token = `${process.pid}\n${Date.now()}-${tempSeq}\n`;
  const recoverDir = `${lockPath}.recover`;

  const makeHandle = (): LockHandle => ({
    path: lockPath,
    token,
    release: () => {
      try {
        if (readFileSync(lockPath, "utf8") === token) {
          rmSync(lockPath, { force: true });
          flushDir(lockDir);
        }
      } catch {
        // Lock was already removed.
      }
    },
  });

  const writeOwnLock = (): boolean => {
    try {
      writeFileSync(lockPath, token, { flag: "wx", mode: 0o600 });
      if (!IS_WIN) {
        try {
          chmodSync(lockPath, 0o600);
        } catch {
          // Ignore on filesystems without POSIX modes.
        }
      }
      flushFile(lockPath);
      flushDir(lockDir);
      return true;
    } catch (error) {
      if ((error as { code?: string }).code === "EEXIST") return false;
      throw error;
    }
  };

  for (let attempt = 0; attempt < 3; attempt++) {
    if (writeOwnLock()) return makeHandle();

    let raw: string;
    try {
      raw = readFileSync(lockPath, "utf8");
    } catch (error) {
      if ((error as { code?: string }).code === "ENOENT") continue;
      throw error;
    }

    const status = isLockHeld(lockPath, raw, isRunning, emptyGraceMs);
    if (status.held) {
      const who = status.owner !== null ? `PID ${status.owner}` : "another process";
      fail("locked", `another hexu (${who}) is changing ${targetLabel}`, "try again when it is done");
    }

    // Serialize stale-lock recovery with an atomic mkdir guard so two racing
    // processes cannot delete each other's newly acquired live lock.
    let haveRecover = false;
    try {
      mkdirSync(recoverDir);
      haveRecover = true;
    } catch (error) {
      if ((error as { code?: string }).code !== "EEXIST") throw error;
      try {
        const ageMs = Date.now() - statSync(recoverDir).mtimeMs;
        if (ageMs >= staleRecoveryMs) {
          rmSync(recoverDir, { recursive: true, force: true });
          continue;
        }
      } catch {
        continue;
      }
      fail("locked", `another hexu is recovering the lock for ${targetLabel}`, "try again in a moment");
    }

    try {
      let currentRaw: string | null = null;
      try {
        currentRaw = readFileSync(lockPath, "utf8");
      } catch (error) {
        if ((error as { code?: string }).code !== "ENOENT") throw error;
      }
      if (currentRaw !== null) {
        const recheck = isLockHeld(lockPath, currentRaw, isRunning, emptyGraceMs);
        if (recheck.held) {
          const who = recheck.owner !== null ? `PID ${recheck.owner}` : "another process";
          fail("locked", `another hexu (${who}) is changing ${targetLabel}`, "try again when it is done");
        }
        rmSync(lockPath, { force: true });
      }
      if (writeOwnLock()) return makeHandle();
    } finally {
      if (haveRecover) rmSync(recoverDir, { recursive: true, force: true });
    }
  }

  fail("locked", `another hexu is changing ${targetLabel}`, "try again when it is done");
}
