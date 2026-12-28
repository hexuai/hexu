// tp: installs, updates and removes turbopaseo's native Paseo from GitHub releases, and runs its daemon.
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
import { configure, fail, restart, showDaemon, start, stop } from "./daemon.ts";

const REPO = "maci0/turbopaseo";
// Not api.github.com, which allows 60 anonymous requests an hour per address. Overridable so a
// mirror or a test server can stand in.
const RELEASES = `${process.env.TP_GITHUB ?? "https://github.com"}/${REPO}/releases`;
const PREFIX = process.env.TP_PREFIX ?? join(homedir(), ".local");
const OPT = join(PREFIX, "opt", "turbopaseo");
const BIN = join(PREFIX, "bin");
const IS_WIN = process.platform === "win32";
const EXE = IS_WIN ? ".exe" : "";
const OS_NAME = IS_WIN ? "windows" : process.platform;
const HOST = `${OS_NAME}-${process.arch}`;

async function get(url: string): Promise<Response> {
  const response = await fetch(url, { headers: { "user-agent": "tp" } });
  if (!response.ok) fail(`${url}: HTTP ${response.status}`);
  return response;
}

/** The tag that the latest release page redirects to. */
async function latestTag(): Promise<string> {
  const url = `${RELEASES}/latest`;
  const response = await fetch(url, { headers: { "user-agent": "tp" }, redirect: "manual" });
  const tag = /\/releases\/tag\/([\w.-]+)$/.exec(response.headers.get("location") ?? "")?.[1];
  if (tag === undefined) fail(`${url}: no release found (HTTP ${response.status})`);
  return tag;
}

/** The release's Paseo tarball. `v0.22.4-12` is the twelfth build of Paseo 0.22.4. */
function tarballName(tag: string): string {
  return `paseo-${tag.replace(/^v/, "").replace(/-\d+$/, "")}-porffor-${HOST}.tar.gz`;
}

function sha256(bytes: Uint8Array): string {
  return createHash("sha256").update(bytes).digest("hex");
}

/** Downloads a file of a release and checks it against the `<name>.sha256` beside it. */
async function download(tag: string, name: string): Promise<Uint8Array> {
  const url = `${RELEASES}/download/${tag}/${name}`;
  const expected = (await (await get(`${url}.sha256`)).text()).split(/\s/)[0];
  const bytes = new Uint8Array(await (await get(url)).arrayBuffer());
  if (sha256(bytes) !== expected) fail(`checksum mismatch for ${name}`);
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
  console.log("start the daemon: tp start; a running one keeps the old binary until: paseo daemon restart");
}

async function install(tag: string): Promise<void> {
  checkPaseoLink();
  const name = tarballName(tag);
  console.log(`downloading ${name} from ${tag}`);
  const bytes = await download(tag, name);
  mkdirSync(OPT, { recursive: true });
  const path = join(OPT, name);
  writeFileSync(path, bytes);
  unpack(path, tag);
  rmSync(path, { force: true });
}

/** Replaces the running tp with the release's, unless they are the same. */
async function updateTp(tag: string): Promise<void> {
  const self = process.execPath;
  const bytes = await download(tag, `tp-${HOST}${EXE}`);
  if (sha256(bytes) === sha256(readFileSync(self))) {
    console.log(`tp is up to date (${tag})`);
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
  console.log(`tp updated to ${tag}`);
}

async function update(): Promise<void> {
  const tag = await latestTag();
  await updateTp(tag);
  if (installedTag() === tag) console.log(`paseo is up to date (${tag})`);
  else await install(tag);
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

/** The installed Paseo, which need not be the one on PATH. */
function installedPaseo(): string {
  const binary = join(OPT, IS_WIN ? (currentRelease() ?? "") : "current", `paseo${EXE}`);
  if (!existsSync(binary)) fail("Paseo is not installed; run: tp install");
  return binary;
}

function status(home: string[]): void {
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
  showDaemon(installedPaseo(), home);
}

const USAGE = `usage: tp <command>
  install [tarball]  install the latest release, or a local dist tarball
  update, upgrade    update tp and Paseo to the latest release
  remove             delete the install and the paseo link (~/.paseo and tp stay)
  start              start the Paseo daemon within the limits of tp config
  stop, restart      stop the daemon with its agents and terminals, or start it again
  config [name] [value]  show or change the limits: memory, swap, cpu, tasks, sandbox
  status             show what is installed, the daemon and its limits
start, stop, restart and status take --home <path> for another daemon than ~/.paseo.
Installs into $TP_PREFIX (now ${PREFIX}): opt/turbopaseo/, bin/${IS_WIN ? "paseo.cmd" : "paseo"}.`;

/** The `--home <path>` that the daemon commands take. */
function homeOption(args: string[]): string[] {
  if (args.length === 0) return [];
  if (args.length !== 2 || args[0] !== "--home") fail("expected nothing or --home <path>");
  return args;
}

async function main(args: string[]): Promise<void> {
  const [command, arg] = args;
  if (command === "install" && arg !== undefined) {
    const sum = readFileSync(`${arg}.sha256`, "utf8").split(/\s/)[0];
    if (sha256(readFileSync(arg)) !== sum) fail(`checksum mismatch for ${arg}`);
    unpack(arg, `local:${basename(arg)}`);
  } else if (command === "install") await install(await latestTag());
  else if (command === "update" || command === "upgrade") await update();
  else if (command === "remove") remove();
  else if (command === "status") status(homeOption(args.slice(1)));
  else if (command === "start") start(installedPaseo(), homeOption(args.slice(1)));
  else if (command === "stop") stop(installedPaseo(), homeOption(args.slice(1)));
  else if (command === "restart") restart(installedPaseo(), homeOption(args.slice(1)));
  else if (command === "config" && args.length <= 3) configure(arg, args[2]);
  else if (command === "help" || command === "--help" || command === "-h") console.log(USAGE);
  else {
    console.error(USAGE);
    process.exit(2);
  }
}

await main(process.argv.slice(2));
