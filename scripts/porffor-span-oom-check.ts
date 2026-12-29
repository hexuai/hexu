// Run with bun scripts/porffor-span-oom-check.ts <prepared Porffor checkout>.
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { spawnSync } from "node:child_process";

const compiler = process.argv[2];
assert.ok(compiler, "Pass the prepared Porffor checkout");
const work = mkdtempSync(join(tmpdir(), "porffor-span-oom-"));

function run(command: string, ...args: string[]) {
  const result = spawnSync(command, args, { encoding: "utf8" });
  assert.ifError(result.error);
  assert.equal(result.status, 0, result.stderr);
  return result.stdout;
}

try {
  const input = join(work, "span.mjs");
  const generated = join(work, "span.c");
  const binary = join(work, "span");
  writeFileSync(input, `
    const retained = [];
    for (let i = 0; i < 32; i++) retained.push(new ArrayBuffer(1531904));
    console.log(retained.length);
  `);
  run(process.env.NODE ?? "node", "--experimental-import-text",
    resolve(compiler, "runtime/index.js"), "c", "-O2", "-j=2", input, "-o", generated);
  const c = readFileSync(generated, "utf8");
  const cap = /^#define PORF_HEAP_LIMIT .+$/m;
  assert.match(c, cap);
  writeFileSync(generated, c.replace(cap, "#define PORF_HEAP_LIMIT (32ull << 20)"));
  run(process.env.CC ?? "cc", "-O1", generated, "-lm", "-o", binary);
  const result = spawnSync("sh", ["-c", 'ulimit -c 0; exec "$1"', "sh", binary], { encoding: "utf8" });
  assert.equal(result.signal, "SIGABRT", result.stderr);
  assert.match(result.stderr, /^porffor: out of memory \(span 188 pages; heap_top=\d+\)$/m);
  const details = /^porffor: span allocation details \(req=(\d+) type=(\d+) live_bytes=(\d+) free_pages=(\d+) largest_free_run=(\d+)\)$/m.exec(result.stderr);
  assert.ok(details, result.stderr);
  const [, request, type, live, free, largest] = details.map(Number);
  assert.equal(Math.ceil(request / 8192), 188);
  assert.ok(type >= 0 && live > 0);
  assert.ok(largest <= free && largest < 188);
} finally {
  rmSync(work, { recursive: true, force: true });
}
