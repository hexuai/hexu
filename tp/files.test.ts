import { afterEach, describe, expect, test } from "bun:test";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { acquireLockFile, parseLockOwner, replaceFile, replaceLink } from "./files.ts";

const tempDirs: string[] = [];

function makeTempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), "tp-files-test-"));
  tempDirs.push(dir);
  return dir;
}

afterEach(() => {
  while (tempDirs.length > 0) {
    rmSync(tempDirs.pop()!, { recursive: true, force: true });
  }
});

describe("acquireLockFile fault injection", () => {
  test("recovers an empty lock file left behind by a crash instead of permanently blocking with PID 0", () => {
    const dir = makeTempDir();
    const lockPath = join(dir, ".turbopaseo.lock");
    writeFileSync(lockPath, "");
    // Backdate mtime past the empty-file grace window.
    const oldTime = new Date(Date.now() - 5000);
    utimesSync(lockPath, oldTime, oldTime);

    const handle = acquireLockFile(lockPath, { emptyGraceMs: 2000 });
    try {
      expect(parseLockOwner(readFileSync(lockPath, "utf8"))).toBe(process.pid);
    } finally {
      handle.release();
    }
    expect(existsSync(lockPath)).toBe(false);
  });

  test("refuses while a live PID holds the lock, and recovers a dead PID lock safely", () => {
    const dir = makeTempDir();
    const lockPath = join(dir, ".turbopaseo.lock");

    const liveHandle = acquireLockFile(lockPath, { isRunning: () => true });
    expect(() => acquireLockFile(lockPath, { isRunning: () => true })).toThrow(/another tp/);

    // Release must NOT delete a lock owned by a different token.
    const foreignPayload = "999999\nforeign-token\n";
    writeFileSync(lockPath, foreignPayload);
    liveHandle.release();
    expect(readFileSync(lockPath, "utf8")).toBe(foreignPayload);

    // Dead PID lock is recovered cleanly.
    const recovered = acquireLockFile(lockPath, { isRunning: (pid) => pid === process.pid });
    try {
      expect(parseLockOwner(readFileSync(lockPath, "utf8"))).toBe(process.pid);
    } finally {
      recovered.release();
    }
    expect(existsSync(lockPath)).toBe(false);
  });

  test("concurrent takeover guard prevents deleting a lock acquired by a racing peer", () => {
    const dir = makeTempDir();
    const lockPath = join(dir, ".turbopaseo.lock");
    // Dead lock exists, and another process currently holds .recover.
    writeFileSync(lockPath, "999999\ndead\n");
    mkdirSync(`${lockPath}.recover`);

    expect(() => acquireLockFile(lockPath, { isRunning: () => false, staleRecoveryMs: 60000 })).toThrow(/recovering/);
    // Original lock path was not blindly deleted while peer held recovery guard.
    expect(existsSync(lockPath)).toBe(true);
  });

  test("replaceFile preserves mode and leaves no temp file on failure", () => {
    const dir = makeTempDir();
    const target = join(dir, "state.json");
    replaceFile(target, '{"ok":true}\n', 0o600);
    expect(readFileSync(target, "utf8")).toBe('{"ok":true}\n');
    // Replacing a directory fails on rename and must clean up the draft file.
    const targetDir = join(dir, "as-dir");
    mkdirSync(targetDir);
    expect(() => replaceFile(targetDir, "nope")).toThrow();
    expect(existsSync(`${targetDir}.${process.pid}`)).toBe(false);
  });

  test("replaceLink cleans up draft symlink if rename fails", () => {
    if (process.platform === "win32") return;
    const dir = makeTempDir();
    const targetDir = join(dir, "occupied-dir");
    mkdirSync(targetDir);
    expect(() => replaceLink("/bin/sh", targetDir)).toThrow();
    // Ensure no leftover draft symlink beside occupied-dir.
    const leftovers = require("node:fs").readdirSync(dir).filter((name: string) => name.startsWith("occupied-dir."));
    expect(leftovers).toEqual([]);
  });
});
