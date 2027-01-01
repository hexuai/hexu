import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const root = resolve(process.argv[2]);
const actual = (process.platform === "win32" ? "windows" : process.platform === "darwin" ? "macos" : "linux") + "-" + process.arch;
assert.equal(actual, process.argv[3]);
const win = process.platform === "win32";
const exe = win ? ".exe" : "";
const lib = win ? ".dll" : process.platform === "darwin" ? ".dylib" : ".so";
const clients = join(root, "aot-plugins");
const native = join(root, "plugin-runtime/prebuilt");
const client = readdirSync(clients).find(f => f.startsWith("shared-board.v1-") && f.endsWith(lib));
const server = readdirSync(native).filter(f => f.endsWith(".plugin" + exe));
assert.ok(client);
assert.equal(server.length, 1);
const digest = createHash("sha256").update(readFileSync(join(clients, client))).digest("hex");
assert.equal(digest, readFileSync(join(clients, client + ".sha256"), "utf8").trim());
const helper = join(native, "hexu-shared-board" + exe);
for (const artifact of [helper, join(clients, client), join(native, server[0])]) {
  const bytes = readFileSync(artifact);
  if (win) {
    assert.equal(bytes.toString("ascii", 0, 2), "MZ");
    assert.equal(bytes.readUInt16LE(bytes.readUInt32LE(60) + 4), 0x8664);
  } else if (process.platform === "linux") {
    assert.equal(bytes.readUInt32BE(), 0x7f454c46);
    assert.equal(bytes.readUInt16LE(18), 62);
  } else {
    assert.equal(bytes.readUInt32LE(), 0xfeedfacf);
    assert.equal(bytes.readUInt32LE(4), process.arch === "arm64" ? 0x100000c : 0x1000007);
  }
}
const dir = mkdtempSync(join(tmpdir(), "board-"));
try {
  const result = execFileSync(helper, [dir], {
    input: '{"action":"list","workspace":"test"}\n', timeout: 10000, encoding: "utf8",
  });
  assert.deepEqual(JSON.parse(result), { boards: [] });
  console.log("Verified", actual, client, server[0], "and helper startup");
} finally {
  rmSync(dir, { recursive: true });
}
