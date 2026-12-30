// Run at boot inside the disposable Firecracker guest, with stdout on the serial console.
import { closeSync, mkdirSync, openSync, readSync } from "node:fs";

function request(path: string): { id: string; argv: string[] } {
  const fd = openSync(path, "r");
  const bytes = Buffer.alloc(1024 * 1024);
  try {
    let offset = 0;
    while (offset < bytes.length) {
      const n = readSync(fd, bytes, offset, 4096, null);
      if (!n) break;
      const end = bytes.subarray(offset, offset + n).indexOf(10);
      if (end >= 0) return JSON.parse(bytes.subarray(0, offset + end).toString());
      offset += n;
    }
    throw new Error("Invalid guest request");
  } finally {
    closeSync(fd);
  }
}

export function runGuest(input: string, archive: string, cwd: string): number {
  const { argv, id } = request(input);
  mkdirSync(cwd, { recursive: true });
  const run = (cmd: string[]) =>
    Bun.spawnSync(cmd, { cwd, stdin: "ignore", stdout: "inherit", stderr: "inherit" }).exitCode;
  let status = 1;
  try {
    if (run(["/usr/bin/tar", "-xf", archive, "--no-same-owner"]) === 0) status = run(argv);
  } finally {
    console.log(`\nTPUI-EXIT ${id} ${status}`);
  }
  return status;
}

if (import.meta.main) process.exit(runGuest("/dev/vdc", "/dev/vdb", "/workspace"));
