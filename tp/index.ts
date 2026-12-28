// tp: installs, updates and removes turbopaseo's native Paseo from GitHub releases.
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  renameSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { homedir } from "node:os";
import { basename, join } from "node:path";

const REPO = "maci0/turbopaseo";
// Overridable so a fork, a mirror or a test server can stand in for api.github.com.
const API = process.env.TP_API ?? "https://api.github.com";
const PREFIX = process.env.TP_PREFIX ?? join(homedir(), ".local");
const OPT = join(PREFIX, "opt", "turbopaseo");
const BIN = join(PREFIX, "bin");
const IS_WIN = process.platform === "win32";
const EXE = IS_WIN ? ".exe" : "";
const OS_NAME = IS_WIN ? "windows" : process.platform;
const HOST = `${OS_NAME}-${process.arch}`;

type Asset = { name: string; browser_download_url: string };
type Release = { tag_name: string; assets: Asset[] };

function fail(message: string): never {
  console.error(`tp: ${message}`);
  process.exit(1);
}

async function get(url: string, accept: string): Promise<Response> {
  const response = await fetch(url, { headers: { accept, "user-agent": "tp" } });
  if (!response.ok) fail(`${url}: HTTP ${response.status}`);
  return response;
}

async function latestRelease(): Promise<Release> {
  const response = await get(`${API}/repos/${REPO}/releases/latest`, "application/vnd.github+json");
  return (await response.json()) as Release;
}

function asset(release: Release, match: (name: string) => boolean, what: string): Asset {
  const found = release.assets.find((a) => match(a.name));
  if (!found) fail(`release ${release.tag_name} has no ${what}`);
  return found;
}

function sha256(bytes: Uint8Array): string {
  return createHash("sha256").update(bytes).digest("hex");
}

/** Downloads an asset and checks it against the `<name>.sha256` asset beside it. */
async function download(release: Release, file: Asset): Promise<Uint8Array> {
  const sum = asset(release, (n) => n === `${file.name}.sha256`, `${file.name}.sha256`);
  const expected = (await (await get(sum.browser_download_url, "application/octet-stream")).text()).split(/\s/)[0];
  const bytes = new Uint8Array(await (await get(file.browser_download_url, "application/octet-stream")).arrayBuffer());
  if (sha256(bytes) !== expected) fail(`checksum mismatch for ${file.name}`);
  return bytes;
}

function readLink(path: string): string | undefined {
  try {
    return lstatSync(path).isSymbolicLink() ? readlinkSync(path) : "";
  } catch {
    return undefined; // missing
  }
}

function installedTag(): string | undefined {
  const file = join(OPT, "release");
  return existsSync(file) ? readFileSync(file, "utf8").trim() : undefined;
}

const PASEO_LINK = join(BIN, IS_WIN ? "paseo.cmd" : "paseo");
const WIN_SHIM_MARKER = "REM turbopaseo";

function currentRelease(): string | undefined {
  const cur = join(OPT, "current");
  if (IS_WIN) return existsSync(cur) ? readFileSync(cur, "utf8").trim() : undefined;
  return readLink(cur);
}

/** Fails unless bin/paseo is missing or managed by tp. */
function checkPaseoLink(): void {
  if (IS_WIN) {
    if (existsSync(PASEO_LINK)) {
      const text = readFileSync(PASEO_LINK, "utf8");
      if (!text.includes(WIN_SHIM_MARKER)) {
        fail(`${PASEO_LINK} exists and is not a turbopaseo shim; move it away first`);
      }
    }
    return;
  }
  const current = readLink(PASEO_LINK);
  if (current !== undefined && !current.startsWith(OPT + "/")) {
    fail(`${PASEO_LINK} exists and is not a turbopaseo link; move it away first`);
  }
}

/** Unpacks a Paseo tarball into OPT and makes it current. */
function unpack(tarball: string, tag: string): void {
  checkPaseoLink();
  const name = basename(tarball).replace(/\.tar\.gz$/, "");
  const stage = join(OPT, ".stage");
  rmSync(stage, { recursive: true, force: true });
  mkdirSync(stage, { recursive: true });
  // tar(1): the runtime has no tar or gzip reader. On Windows prefer System32 bsdtar over MSYS GNU tar.
  const winTar = IS_WIN ? join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe") : "";
  const tarBin = IS_WIN && existsSync(winTar) ? winTar : "tar";
  const tar = spawnSync(tarBin, ["-xzf", tarball, "-C", stage], { stdio: "inherit" });
  if (tar.status !== 0) fail(`tar failed on ${tarball}`);
  if (!existsSync(join(stage, name, `paseo${EXE}`))) fail(`${tarball} holds no ${name}/paseo${EXE}`);
  rmSync(join(OPT, name), { recursive: true, force: true });
  renameSync(join(stage, name), join(OPT, name));
  rmSync(stage, { recursive: true, force: true });
  rmSync(join(OPT, "current"), { force: true });
  if (IS_WIN) writeFileSync(join(OPT, "current"), `${name}\n`);
  else symlinkSync(name, join(OPT, "current"));
  writeFileSync(join(OPT, "release"), `${tag}\n`);
  mkdirSync(BIN, { recursive: true });
  rmSync(PASEO_LINK, { force: true });
  if (IS_WIN) {
    const exePath = join(OPT, name, "paseo.exe");
    writeFileSync(PASEO_LINK, `@echo off\r\n${WIN_SHIM_MARKER}\r\n"${exePath}" %*\r\n`);
  } else {
    symlinkSync(join(OPT, "current", "paseo"), PASEO_LINK);
  }
  for (const old of readdirSync(OPT)) {
    if (old.startsWith("paseo-") && old !== name) rmSync(join(OPT, old), { recursive: true, force: true });
  }
  console.log(`installed ${name} (${tag}) in ${OPT}`);
  console.log("a running daemon keeps the old binary until: paseo daemon restart");
}

async function install(release: Release): Promise<void> {
  checkPaseoLink();
  const tarball = asset(release, (n) => n.startsWith("paseo-") && n.endsWith(`-${HOST}.tar.gz`), "Paseo tarball");
  console.log(`downloading ${tarball.name} from ${release.tag_name}`);
  const bytes = await download(release, tarball);
  mkdirSync(OPT, { recursive: true });
  const path = join(OPT, tarball.name);
  writeFileSync(path, bytes);
  unpack(path, release.tag_name);
  rmSync(path, { force: true });
}

/** Replaces the running tp with the release's, unless they are the same. */
async function updateTp(release: Release): Promise<void> {
  const self = process.execPath;
  const file = asset(release, (n) => n === `tp-${HOST}${EXE}`, "tp binary");
  const bytes = await download(release, file);
  if (sha256(bytes) === sha256(readFileSync(self))) {
    console.log(`tp is up to date (${release.tag_name})`);
    return;
  }
  writeFileSync(`${self}.new`, bytes);
  if (!IS_WIN) chmodSync(`${self}.new`, 0o755);
  if (IS_WIN) {
    const old = `${self}.old`;
    rmSync(old, { force: true });
    renameSync(self, old);
  }
  renameSync(`${self}.new`, self);
  console.log(`tp updated to ${release.tag_name}`);
}

async function update(): Promise<void> {
  const release = await latestRelease();
  await updateTp(release);
  if (installedTag() === release.tag_name) console.log(`paseo is up to date (${release.tag_name})`);
  else await install(release);
}

function remove(): void {
  if (IS_WIN) {
    if (existsSync(PASEO_LINK) && readFileSync(PASEO_LINK, "utf8").includes(WIN_SHIM_MARKER)) {
      rmSync(PASEO_LINK);
    } else if (existsSync(PASEO_LINK)) {
      console.error(`tp: left ${PASEO_LINK}, not a turbopaseo shim`);
    }
  } else {
    const target = readLink(PASEO_LINK);
    if (target !== undefined && target.startsWith(OPT + "/")) rmSync(PASEO_LINK);
    else if (target !== undefined) console.error(`tp: left ${PASEO_LINK}, not a turbopaseo link`);
  }
  rmSync(OPT, { recursive: true, force: true });
  console.log(`removed ${OPT}; ~/.paseo and tp stay`);
}

function status(): void {
  const tag = installedTag();
  if (tag === undefined) {
    console.log(`not installed in ${PREFIX}`);
    return;
  }
  const current = currentRelease();
  console.log(`installed: ${current} (${tag}) in ${OPT}`);
  if (IS_WIN) {
    console.log(`paseo: ${PASEO_LINK} -> ${current ? join(OPT, current, "paseo.exe") : "missing"}`);
  } else {
    console.log(`paseo: ${PASEO_LINK} -> ${readLink(PASEO_LINK) ?? "missing"}`);
  }
}

const USAGE = `usage: tp <command>
  install [tarball]  install the latest release, or a local dist tarball
  update, upgrade    update tp and Paseo to the latest release
  remove             delete the install and the paseo link (~/.paseo and tp stay)
  status             show what is installed
Installs into $TP_PREFIX (now ${PREFIX}): opt/turbopaseo/, bin/${IS_WIN ? "paseo.cmd" : "paseo"}.`;

async function main(args: string[]): Promise<void> {
  const [command, arg] = args;
  if (command === "install" && arg !== undefined) {
    const sum = readFileSync(`${arg}.sha256`, "utf8").split(/\s/)[0];
    if (sha256(readFileSync(arg)) !== sum) fail(`checksum mismatch for ${arg}`);
    unpack(arg, `local:${basename(arg)}`);
  } else if (command === "install") await install(await latestRelease());
  else if (command === "update" || command === "upgrade") await update();
  else if (command === "remove") remove();
  else if (command === "status") status();
  else if (command === "help" || command === "--help" || command === "-h") console.log(USAGE);
  else {
    console.error(USAGE);
    process.exit(2);
  }
}

await main(process.argv.slice(2));
