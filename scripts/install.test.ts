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
let apiReleases: Array<{ tag_name: string; draft?: boolean; prerelease?: boolean; assets: Array<{ name: string }> }> | null = null;

const server = createServer((request, response) => {
  const path = request.url!;
  if (broken !== "" && path.includes(broken)) return response.writeHead(500).end();
  if (path.startsWith(`/repos${REPO}/releases`)) {
    if (apiReleases === null) return response.writeHead(404).end();
    return response.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify(apiReleases));
  }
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
function image(version: string, status = 0, bundleName = "TurboPaseo.app"): Buffer {
  const folder = mkdtempSync(join(root, "image-"));
  const bin = join(folder, "disk", bundleName, "Contents", "MacOS");
  mkdirSync(bin, { recursive: true });
  program(join(bin, "TPUI"), `echo ${version}; exit ${status}`);
  const file = join(folder, DMG);
  if (IS_MAC) execFileSync("hdiutil", ["create", "-quiet", "-srcfolder", join(folder, "disk"), "-format", "ULFO", file]);
  else execFileSync("tar", ["-cf", file, "-C", join(folder, "disk"), "."]);
  return readFileSync(file);
}

function release(
  tag: string,
  assets: Record<string, Buffer | string>,
  opts: { makeLatest?: boolean; draft?: boolean; prerelease?: boolean } = {},
): void {
  const isLatest = opts.makeLatest ?? true;
  if (!opts.draft && !opts.prerelease) tags.unshift(tag);
  if (isLatest) latest = tag;
  for (const [name, content] of Object.entries(assets)) {
    const bytes = Buffer.from(content);
    const sum = createHash("sha256").update(bytes).digest("hex");
    files.set(`${REPO}/releases/download/${tag}/${name}`, bytes);
    files.set(`${REPO}/releases/download/${tag}/${name}.sha256`, Buffer.from(`${sum}  ${name}\n`));
  }
  if (apiReleases !== null) {
    apiReleases.unshift({
      tag_name: tag,
      draft: opts.draft ?? false,
      prerelease: opts.prerelease ?? false,
      assets: Object.keys(assets).flatMap((name) => [{ name }, { name: `${name}.sha256` }]),
    });
  }
}

/** A tp that writes down its arguments. */
const tp = (tag: string) => `#!/bin/sh\necho "${tag} $1 \${2##*/}" >> "$TP_PREFIX/calls"\n`;

function reset(enableApi = false): void {
  files.clear();
  tags = [];
  broken = "";
  apiReleases = enableApi ? [] : null;
}

type InstallFixture = {
  existing?: "home-turbopaseo" | "home-legacy" | "system-turbopaseo" | "system-legacy" | "none";
  writableSystemApps?: boolean;
};

/** Runs the script in a new isolated home and system Applications directory. */
async function install(opts: InstallFixture = {}) {
  const existing = opts.existing ?? "home-turbopaseo";
  const home = mkdtempSync(join(root, "home "));
  const systemApps = join(home, "system-apps");
  if (opts.writableSystemApps || existing === "system-turbopaseo" || existing === "system-legacy") {
    mkdirSync(systemApps, { recursive: true });
  }
  const seed = (folder: string, bundleName: string) => {
    const bundle = join(folder, bundleName);
    mkdirSync(join(bundle, "Contents", "MacOS"), { recursive: true });
    program(join(bundle, "Contents", "MacOS", "TPUI"), "echo old");
  };
  if (existing === "home-turbopaseo") seed(join(home, "Applications"), "TurboPaseo.app");
  if (existing === "home-legacy") seed(join(home, "Applications"), "TPUI.app");
  if (existing === "system-turbopaseo") seed(systemApps, "TurboPaseo.app");
  if (existing === "system-legacy") seed(systemApps, "TPUI.app");

  const targetFolder =
    existing === "system-turbopaseo" || existing === "system-legacy" || (existing === "none" && opts.writableSystemApps)
      ? systemApps
      : join(home, "Applications");
  const app = join(targetFolder, "TurboPaseo.app");
  const legacyApp = join(targetFolder, "TPUI.app");

  const env = {
    ...process.env,
    HOME: home,
    TP_PREFIX: join(home, "prefix"),
    TP_SYSTEM_APPLICATIONS: systemApps,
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
  const runVersion = (bundle: string) => {
    const exe = join(bundle, "Contents", "MacOS", "TPUI");
    return existsSync(exe) ? execFileSync(exe, { encoding: "utf8" }).trim() : undefined;
  };
  return {
    status,
    output,
    app,
    legacyApp,
    version: runVersion(app),
    legacyVersion: runVersion(legacyApp),
    calls: text(join(home, "prefix", "calls")),
    record: text(join(home, "prefix", "opt", "turbopaseo", "tpui-macos.json")),
    applications: existsSync(targetFolder) ? readdirSync(targetFolder) : [],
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

test("installs tp, the daemon and TurboPaseo.app of the latest release", async () => {
  reset();
  release("v1-1", { [TP]: tp("v1-1"), [PASEO]: "daemon", [DMG]: image("one") });
  const done = await install();
  assert.equal(done.status, 0, done.output);
  assert.equal(done.calls, "v1-1 install \n");
  assert.equal(done.version, "one");
  assert.deepEqual(done.applications, ["TurboPaseo.app"], "a draft stays");
  assert.deepEqual(done.commands, ["tp"]);
  const sum = createHash("sha256").update(files.get(`${REPO}/releases/download/v1-1/${DMG}`)!).digest("hex");
  assert.deepEqual(JSON.parse(done.record!), { tag: "v1-1", sha256: sum, path: done.app });
});

test("installs into /Applications when writable and falls back to ~/Applications", async () => {
  reset();
  release("v1-1", { [TP]: tp("v1-1"), [DMG]: image("one") });
  const systemDone = await install({ existing: "none", writableSystemApps: true });
  assert.equal(systemDone.status, 0, systemDone.output);
  assert.equal(systemDone.version, "one");
  assert.deepEqual(systemDone.applications, ["TurboPaseo.app"]);
  assert.equal(JSON.parse(systemDone.record!).path, systemDone.app);

  const userDone = await install({ existing: "none", writableSystemApps: false });
  assert.equal(userDone.status, 0, userDone.output);
  assert.equal(userDone.version, "one");
  assert.deepEqual(userDone.applications, ["TurboPaseo.app"]);
  assert.equal(JSON.parse(userDone.record!).path, userDone.app);
});

test("migrates existing /Applications/TPUI.app and ~/Applications/TPUI.app to TurboPaseo.app", async () => {
  reset();
  release("v1-1", { [TP]: tp("v1-1"), [DMG]: image("two") });
  for (const existing of ["system-legacy", "home-legacy"] as const) {
    const done = await install({ existing });
    assert.equal(done.status, 0, done.output);
    assert.equal(done.version, "two");
    assert.equal(done.legacyVersion, undefined, "legacy TPUI.app should be removed");
    assert.deepEqual(done.applications, ["TurboPaseo.app"]);
    assert.equal(JSON.parse(done.record!).path, done.app);
  }
});

test("installs from a legacy DMG containing TPUI.app as TurboPaseo.app", async () => {
  reset();
  release("v1-1", { [TP]: tp("v1-1"), [DMG]: image("legacy-dmg", 0, "TPUI.app") });
  const done = await install({ existing: "system-legacy" });
  assert.equal(done.status, 0, done.output);
  assert.equal(done.version, "legacy-dmg");
  assert.deepEqual(done.applications, ["TurboPaseo.app"]);
  assert.equal(JSON.parse(done.record!).path, done.app);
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
  assert.deepEqual(done.applications, ["TurboPaseo.app"], "a draft stays");

  // Legacy TPUI.app must also stay intact if migration fails before swap.
  const legacyFailed = await install({ existing: "system-legacy" });
  assert.equal(legacyFailed.status, 1);
  assert.equal(legacyFailed.legacyVersion, "old");
  assert.deepEqual(legacyFailed.applications, ["TPUI.app"], "legacy app stays intact on failure");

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

test("resolves decoupled tpui-v* release alongside /releases/latest daemon release on macOS", async () => {
  reset(true);
  release("v0.23.0-tp-12", { [TP]: tp("v0.23.0-tp-12"), [PASEO]: "daemon", [DMG]: image("0.23.0-tp-12") });
  release("tpui-v1.0.0", { [DMG]: image("1.0.0") }, { makeLatest: false });
  release("tpui-v1.0.1", { "tpui-linux-x64": "linux-only" }, { makeLatest: false });
  release("tpui-v1.0.2", { [DMG]: image("draft-ui") }, { makeLatest: false, draft: true });
  release("tpui-v1.0.2-rc1", { [DMG]: image("pre-ui") }, { makeLatest: false, prerelease: true });

  const done = await install();
  assert.equal(done.status, 0, done.output);
  assert.equal(done.calls, "v0.23.0-tp-12 install \n");
  assert.equal(done.version, "1.0.0");
  assert.equal(JSON.parse(done.record!).tag, "tpui-v1.0.0");
});

test("falls back cleanly to /releases/latest when the releases API is unavailable", async () => {
  reset(true);
  release("v0.23.0-tp-12", { [TP]: tp("v0.23.0-tp-12"), [PASEO]: "daemon", [DMG]: image("0.23.0-tp-12") });
  release("tpui-v1.0.0", { [DMG]: image("1.0.0") }, { makeLatest: false });
  apiReleases = null; // Simulate GitHub API 404/unavailable.

  const done = await install();
  assert.equal(done.status, 0, done.output);
  assert.equal(done.calls, "v0.23.0-tp-12 install \n");
  assert.equal(done.version, "0.23.0-tp-12");
  assert.equal(JSON.parse(done.record!).tag, "v0.23.0-tp-12");
});

test("installs newer decoupled tpui-v* binary on Linux x64 when /releases/latest is an older daemon tag", async () => {
  if (IS_MAC) return;
  reset(true);
  const home = mkdtempSync(join(root, "linux-home-"));
  const linuxBin = join(root, "linux-bin");
  mkdirSync(linuxBin, { recursive: true });
  program(join(linuxBin, "uname"), 'case "$1" in -s) echo Linux ;; *) echo x86_64 ;; esac');

  const linuxTp = `#!/bin/sh
mkdir -p "$TP_PREFIX/opt/turbopaseo/paseo-0.23.0/bin" "$TP_PREFIX/bin"
ln -sfn paseo-0.23.0 "$TP_PREFIX/opt/turbopaseo/current"
printf '#!/bin/sh\\necho tpui-old\\n' > "$TP_PREFIX/opt/turbopaseo/current/tpui"
chmod 755 "$TP_PREFIX/opt/turbopaseo/current/tpui"
printf 'v0.23.0-tp-12\\n' > "$TP_PREFIX/opt/turbopaseo/current/.tp-tpui-tag"
ln -sfn "$TP_PREFIX/opt/turbopaseo/current/tpui" "$TP_PREFIX/bin/tpui"
echo "v0.23.0-tp-12 $1" >> "$TP_PREFIX/calls"
`;
  const linuxUiNew = `#!/bin/sh
if [ "$1" = "--version" ]; then echo "tpui 1.0.1"; exit 0; fi
if [ "$1" = "desktop-files" ]; then exit 0; fi
echo "tpui-1.0.1"
`;
  release("v0.23.0-tp-12", { "tp-linux-x64": linuxTp, "tpui-linux-x64": "#!/bin/sh\necho old\n" });
  release("tpui-v1.0.0", { "tpui-linux-x64": "#!/bin/sh\necho 1.0.0\n" }, { makeLatest: false });
  release("tpui-v1.0.1", { "tpui-linux-x64": linuxUiNew }, { makeLatest: false });

  const env = {
    ...process.env,
    HOME: home,
    TP_PREFIX: join(home, "prefix"),
    TP_GITHUB: `http://127.0.0.1:${(server.address() as AddressInfo).port}`,
    PATH: `${linuxBin}:${process.env.PATH}`,
  };
  const child = spawn("sh", [], { env, stdio: ["pipe", "pipe", "pipe"] });
  child.stdin.end(readFileSync(SCRIPT));
  let output = "";
  for (const stream of [child.stdout, child.stderr]) stream.on("data", (data) => (output += data));
  const status = await new Promise<number | null>((resolve) => child.on("close", resolve));
  assert.equal(status, 0, output);
  assert.equal(readFileSync(join(home, "prefix", "calls"), "utf8"), "v0.23.0-tp-12 install\n");
  assert.equal(
    readFileSync(join(home, "prefix", "opt", "turbopaseo", "current", ".tp-tpui-tag"), "utf8").trim(),
    "tpui-v1.0.1",
  );
  assert.equal(
    execFileSync(join(home, "prefix", "bin", "tpui"), ["--version"], { encoding: "utf8" }).trim(),
    "tpui 1.0.1",
  );
});
