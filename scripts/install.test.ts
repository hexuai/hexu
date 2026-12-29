// Runs install.sh for macOS against a stand-in for GitHub. On a Mac it uses the real disk image
// tools, elsewhere fakes of them. Run: node --test scripts/install.test.ts
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";

const SCRIPT = join(import.meta.dirname, "..", "install.sh");
const IS_MAC = process.platform === "darwin";
const HOST = IS_MAC && process.arch === "x64" ? "darwin-x64" : "darwin-arm64";
const TP = `tp-${HOST}`;
const PASEO = `paseo-tp-${HOST}`;
const DMG = "tpui-macos.dmg";
const REPO = "/maci0/turbopaseo";

const root = mkdtempSync(join(tmpdir(), "install-test-"));
const files = new Map<string, Buffer>();
let tags: string[] = [];
let latest = "";
let broken = "";

const server = createServer((request, response) => {
  const path = request.url!;
  if (broken !== "" && path.includes(broken)) return response.writeHead(500).end();
  if (path === `${REPO}/releases/latest`) {
    return response.writeHead(302, { location: `http://${request.headers.host}${REPO}/releases/tag/${latest}` }).end();
  }
  if (path === `${REPO}/releases.atom`) {
    const link = (tag: string) => `  <link rel="alternate" type="text/html" href="https://github.com${REPO}/releases/tag/${tag}"/>\n`;
    return response.end(`<feed>\n${tags.map(link).join("")}</feed>\n`);
  }
  const body = files.get(path);
  return body === undefined ? response.writeHead(404).end() : response.end(body);
});

function program(path: string, text: string): void {
  writeFileSync(path, `#!/bin/sh\n${text}\n`);
  chmodSync(path, 0o755);
}

/** An image of an app that prints `version`. The fake tools take a tar file for one. */
function image(version: string, status = 0): Buffer {
  const folder = mkdtempSync(join(root, "image-"));
  const bin = join(folder, "disk", "TPUI.app", "Contents", "MacOS");
  mkdirSync(bin, { recursive: true });
  program(join(bin, "TPUI"), `echo ${version}; exit ${status}`);
  const file = join(folder, DMG);
  if (IS_MAC) execFileSync("hdiutil", ["create", "-quiet", "-srcfolder", join(folder, "disk"), "-format", "ULFO", file]);
  else execFileSync("tar", ["-cf", file, "-C", join(folder, "disk"), "."]);
  return readFileSync(file);
}

function release(tag: string, assets: Record<string, Buffer | string>): void {
  tags.unshift(tag);
  latest = tag;
  for (const [name, content] of Object.entries(assets)) {
    const bytes = Buffer.from(content);
    const sum = createHash("sha256").update(bytes).digest("hex");
    files.set(`${REPO}/releases/download/${tag}/${name}`, bytes);
    files.set(`${REPO}/releases/download/${tag}/${name}.sha256`, Buffer.from(`${sum}  ${name}\n`));
  }
}

/** A tp that writes down its arguments. */
const tp = (tag: string) => `#!/bin/sh\necho "${tag} $1 \${2##*/}" >> "$TP_PREFIX/calls"\n`;

function reset(): void {
  files.clear();
  tags = [];
  broken = "";
}

/** Runs the script in a new home. An app is there already, so that a Mac keeps its own in /Applications. */
async function install(before = true) {
  const home = mkdtempSync(join(root, "home "));
  const app = join(home, "Applications", "TPUI.app");
  if (before) {
    mkdirSync(join(app, "Contents", "MacOS"), { recursive: true });
    program(join(app, "Contents", "MacOS", "TPUI"), "echo old");
  }
  const env = {
    ...process.env,
    HOME: home,
    TP_PREFIX: join(home, "prefix"),
    TP_GITHUB: `http://127.0.0.1:${(server.address() as AddressInfo).port}`,
    PATH: `${IS_MAC ? "" : `${join(root, "bin")}:`}${process.env.PATH}`,
  };
  // From standard input, as `curl | sh` does. A child that reads it would eat the script.
  const child = spawn("sh", [], { env, stdio: ["pipe", "pipe", "pipe"] });
  child.stdin.end(readFileSync(SCRIPT));
  let output = "";
  for (const stream of [child.stdout, child.stderr]) stream.on("data", (data) => (output += data));
  const status = await new Promise<number | null>((resolve) => child.on("close", resolve));
  const text = (path: string) => (existsSync(path) ? readFileSync(path, "utf8") : undefined);
  const exe = join(app, "Contents", "MacOS", "TPUI");
  return {
    status,
    output,
    app,
    version: existsSync(exe) ? execFileSync(exe, { encoding: "utf8" }).trim() : undefined,
    calls: text(join(home, "prefix", "calls")),
    record: text(join(home, "prefix", "opt", "turbopaseo", "tpui-macos.json")),
    applications: existsSync(join(home, "Applications")) ? readdirSync(join(home, "Applications")) : [],
    commands: existsSync(join(home, "prefix", "bin")) ? readdirSync(join(home, "prefix", "bin")) : [],
  };
}

before(async () => {
  const bin = join(root, "bin");
  mkdirSync(bin);
  program(join(bin, "uname"), 'case "$1" in -s) echo Darwin ;; *) echo arm64 ;; esac');
  // attach: the mount point and the image are the last two arguments.
  program(join(bin, "hdiutil"), 'cat; [ "$1" = attach ] || exit 0\nwhile [ $# -gt 2 ]; do shift; done\ntar -xf "$2" -C "$1"');
  program(join(bin, "ditto"), 'cp -R "$1" "$2"');
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
});

after(() => {
  server.close();
  rmSync(root, { recursive: true, force: true });
});

test("installs tp, the daemon and TPUI of the latest release", async () => {
  reset();
  release("v1-1", { [TP]: tp("v1-1"), [PASEO]: "daemon", [DMG]: image("one") });
  const done = await install();
  assert.equal(done.status, 0, done.output);
  assert.equal(done.calls, "v1-1 install \n");
  assert.equal(done.version, "one");
  assert.deepEqual(done.applications, ["TPUI.app"], "a draft stays");
  assert.deepEqual(done.commands, ["tp"]);
  const sum = createHash("sha256").update(files.get(`${REPO}/releases/download/v1-1/${DMG}`)!).digest("hex");
  assert.deepEqual(JSON.parse(done.record!), { tag: "v1-1", sha256: sum, path: done.app });
});

test("makes ~/Applications", { skip: existsSync("/Applications/TPUI.app") && "this Mac has TPUI" }, async () => {
  reset();
  release("v1-1", { [TP]: tp("v1-1"), [DMG]: image("one") });
  const done = await install(false);
  assert.equal(done.status, 0, done.output);
  assert.equal(done.version, "one");
});

test("takes the files of an older release while the latest has none for macOS", async () => {
  reset();
  release("v1-1", { [TP]: tp("v1-1"), [PASEO]: "daemon", [DMG]: image("one") });
  release("v1-2", { [TP]: tp("v1-2"), [PASEO]: "daemon" });
  release("v1-3", { "tp-linux-x64": "" });
  tags.unshift("v1-4"); // a tag newer than the latest release is not one to install
  const done = await install();
  assert.equal(done.status, 0, done.output);
  assert.equal(done.calls, `v1-2 install ${PASEO}\n`);
  assert.equal(done.version, "one");
  assert.equal(JSON.parse(done.record!).tag, "v1-1");
});

test("installs the daemon and fails if no release has TPUI", async () => {
  reset();
  release("v1-1", { [TP]: tp("v1-1") });
  const done = await install();
  assert.equal(done.status, 1);
  assert.match(done.output, /TPUI is not\n$/);
  assert.equal(done.calls, "v1-1 install \n");
  assert.equal(done.version, "old");
});

test("keeps the old app if the new one is damaged or does not start", async () => {
  reset();
  release("v1-1", { [TP]: tp("v1-1"), [DMG]: image("one", 1) });
  let done = await install();
  assert.equal(done.status, 1);
  assert.match(done.output, /does not start on this Mac/);
  assert.equal(done.version, "old");
  assert.deepEqual(done.applications, ["TPUI.app"], "a draft stays");
  files.set(`${REPO}/releases/download/v1-1/${DMG}`, Buffer.from("damaged"));
  done = await install();
  assert.equal(done.status, 1);
  assert.equal(done.version, "old");
  assert.equal(done.record, undefined);
  assert.equal(done.calls, "v1-1 install \n");
});

test("does not take a server error for a missing file", async () => {
  reset();
  release("v1-1", { [TP]: tp("v1-1") });
  release("v1-2", { [TP]: tp("v1-2") });
  broken = `v1-2/${TP}.sha256`;
  const done = await install();
  assert.equal(done.status, 1);
  assert.match(done.output, /HTTP 500/);
  assert.equal(done.calls, undefined);
});

test("says that nothing is there for macOS", async () => {
  reset();
  release("v1-1", { "tp-linux-x64": "" });
  const done = await install();
  assert.equal(done.status, 1);
  assert.match(done.output, new RegExp(`No release has ${TP} yet`));
});
