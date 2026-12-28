// tp: installs, updates and removes turbopaseo's native Paseo from GitHub releases, and runs its daemon.
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readFileSync,
  readlinkSync,
  renameSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { homedir } from "node:os";
import { basename, dirname, join } from "node:path";
import { checkSetting, help, note, parse, progress, REPO, report, result, schema, warn } from "./cli.ts";
import type { Invocation } from "./cli.ts";
import { daemonStatus, daemonText, restart, start, stop } from "./daemon.ts";
import { fail } from "./errors.ts";
import { CONFIG, saveSetting, savedConfig, SETTINGS, settingRow } from "./settings.ts";
import { VERSION } from "./version.ts";

// Not api.github.com, which allows 60 anonymous requests an hour per address. Overridable so a
// mirror or a test server can stand in.
const RELEASES = `${process.env.TP_GITHUB ?? "https://github.com"}/${REPO}/releases`;
const PREFIX = process.env.TP_PREFIX ?? join(homedir(), ".local");
/** Without data for this long a download fails. */
const STALL_MS = 30_000;
/** Read at the start: Linux reports another path once an update has replaced the file. */
const SELF = process.execPath;
const OPT = join(PREFIX, "opt", "turbopaseo");
const BIN = join(PREFIX, "bin");
const IS_WIN = process.platform === "win32";
const EXE = IS_WIN ? ".exe" : "";
const OS_NAME = IS_WIN ? "windows" : process.platform;
const HOST = `${OS_NAME}-${process.arch}`;

/** Fetches a page or file. The signal ends it if the server does not answer in time. */
async function get(url: string, redirect: "follow" | "manual" = "follow", signal = AbortSignal.timeout(STALL_MS)): Promise<Response> {
  let response: Response;
  try {
    response = await fetch(url, { headers: { "user-agent": "tp" }, redirect, signal });
  } catch (error) {
    if ((error as Error).name === "TimeoutError" || signal.aborted) fail("timeout", `${url}: no answer`, "try again");
    const code = (error as { cause?: { code?: string } }).cause?.code;
    fail("unavailable", `cannot reach ${new URL(url).host}${code === undefined ? "" : ` (${code})`}`, "check the network and try again");
  }
  if (response.status === 404) fail("not_found", `${url} does not exist`);
  if (response.status >= 400) fail("unavailable", `${url}: HTTP ${response.status}`, "try again later");
  return response;
}

/** The tag that the latest release page redirects to. */
async function latestTag(): Promise<string> {
  const url = `${RELEASES}/latest`;
  const response = await get(url, "manual");
  const tag = /\/releases\/tag\/([\w.-]+)$/.exec(response.headers.get("location") ?? "")?.[1];
  if (tag === undefined) fail("not_found", `${url}: no release found (HTTP ${response.status})`);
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
async function fetchSha256(tag: string, name: string): Promise<string> {
  const url = `${RELEASES}/download/${tag}/${name}.sha256`;
  return (await (await get(url)).text()).split(/\s/)[0];
}

async function download(tag: string, name: string, prechecked?: string): Promise<Uint8Array> {
  const url = `${RELEASES}/download/${tag}/${name}`;
  const expected = prechecked ?? (await fetchSha256(tag, name));
  const stall = new AbortController();
  let timer = setTimeout(() => stall.abort(), STALL_MS);
  const chunks: Uint8Array[] = [];
  let done = 0;
  try {
    const response = await get(url, "follow", stall.signal);
    const total = Number(response.headers.get("content-length"));
    const label = `downloading ${name} from ${tag}${total > 0 ? ` (${(total / 1024 ** 2).toFixed(1)} MB)` : ""}`;
    const show = progress(label, total);
    if (show === undefined) note(label);
    const reader = response.body!.getReader();
    for (let part = await reader.read(); !part.done; part = await reader.read()) {
      clearTimeout(timer);
      timer = setTimeout(() => stall.abort(), STALL_MS);
      chunks.push(part.value);
      done += part.value.length;
      show?.(done);
    }
  } catch (error) {
    if (stall.signal.aborted) fail("timeout", `${url}: no data for ${STALL_MS / 1000} seconds`, "try again");
    if (error instanceof TypeError) fail("unavailable", `${url}: the connection broke`, "try again");
    throw error;
  } finally {
    clearTimeout(timer);
  }
  const buf = Buffer.concat(chunks);
  const bytes = new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
  if (sha256(bytes) !== expected) fail("checksum", `checksum mismatch for ${name}`, "try again");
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

/** The desktop client, which only the Linux release has. */
const UI_LINK = join(BIN, "tpui");
const UI_ENTRY = join(PREFIX, "share", "applications", "tpui.desktop");
const UI_MARKER = "X-Turbopaseo-Managed=true";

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
        fail("conflict", `${PASEO_LINK} exists and is not a turbopaseo shim`, "move it away first");
      }
    }
    return;
  }
  const current = readLink(PASEO_LINK);
  if (current !== undefined && !current.startsWith(OPT + "/")) {
    fail("conflict", `${PASEO_LINK} exists and is not a turbopaseo link`, "move it away first");
  }
}

/** Links tpui and adds it to the desktop's menu, if the release has it. Returns whether that changed anything. */
function linkUi(): boolean {
  if (!existsSync(join(OPT, "current", "tpui"))) return removeUi();
  const target = join(OPT, "current", "tpui");
  const link = readLink(UI_LINK);
  if (link !== undefined && !link.startsWith(OPT + "/")) {
    warn(`left ${UI_LINK}, not a turbopaseo link; the installed one is ${target}`);
    return false;
  }
  // The menu needs absolute paths, and quotes around a path with spaces.
  const entry = readFileSync(join(OPT, "current", "tpui.desktop"), "utf8")
    .replace(/^Exec=.*$/m, () => `Exec="${UI_LINK.replace(/["\\`$]/g, "\\$&").replace(/%/g, "%%")}"`)
    .replace(/^Icon=.*$/m, () => `Icon=${join(OPT, "current", "tpui.png")}`)
    .replace(/\n*$/, `\n${UI_MARKER}\n`);
  const old = existsSync(UI_ENTRY) ? readFileSync(UI_ENTRY, "utf8") : undefined;
  if (link === target && (old === entry || (old !== undefined && !old.includes(UI_MARKER)))) return false;
  if (link !== target) {
    mkdirSync(BIN, { recursive: true });
    rmSync(UI_LINK, { force: true });
    symlinkSync(target, UI_LINK);
  }
  if (old === undefined || old.includes(UI_MARKER)) {
    mkdirSync(dirname(UI_ENTRY), { recursive: true });
    writeFileSync(UI_ENTRY, entry);
  }
  return true;
}

/** Removes what linkUi made. Returns whether there was anything. */
function removeUi(): boolean {
  const linked = readLink(UI_LINK)?.startsWith(OPT + "/") === true;
  if (linked) rmSync(UI_LINK);
  const listed = existsSync(UI_ENTRY) && readFileSync(UI_ENTRY, "utf8").includes(UI_MARKER);
  if (listed) rmSync(UI_ENTRY);
  return linked || listed;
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
  const tar = spawnSync(tarBin, ["-xzf", tarball, "-C", stage], { stdio: ["ignore", "ignore", "inherit"] });
  if (tar.status !== 0) fail("io", `tar failed on ${tarball}`);
  if (!existsSync(join(stage, name, `paseo${EXE}`))) fail("not_found", `${tarball} holds no ${name}/paseo${EXE}`);
  // Running daemons can still load files from their original release directory.
  let release = name;
  for (let revision = 2; existsSync(join(OPT, release)); revision++) release = `${name}-${revision}`;
  renameSync(join(stage, name), join(OPT, release));
  const current = join(OPT, "current");
  const next = join(stage, "current");
  if (IS_WIN) writeFileSync(next, `${release}\n`);
  else symlinkSync(release, next);
  renameSync(next, current);
  rmSync(stage, { recursive: true, force: true });
  writeFileSync(join(OPT, "release"), `${tag}\n`);
  mkdirSync(BIN, { recursive: true });
  rmSync(PASEO_LINK, { force: true });
  if (IS_WIN) {
    const exePath = join(OPT, release, "paseo.exe");
    writeFileSync(PASEO_LINK, `@echo off\r\n${WIN_SHIM_MARKER}\r\n"${exePath}" %*\r\n`);
  } else {
    symlinkSync(join(OPT, "current", "paseo"), PASEO_LINK);
    linkUi();
  }
}

/** Runs a change of the installation while no other tp makes one. */
async function locked<T>(change: () => Promise<T>): Promise<T> {
  const lock = join(PREFIX, "opt", ".turbopaseo.lock");
  mkdirSync(dirname(lock), { recursive: true });
  for (let attempt = 0; ; attempt++) {
    try {
      writeFileSync(lock, String(process.pid), { flag: "wx" });
      break;
    } catch (error) {
      if ((error as { code?: string }).code !== "EEXIST") throw error;
      const owner = Number(readFileSync(lock, "utf8"));
      if (attempt > 0 || isRunning(owner)) fail("locked", `another tp (PID ${owner}) is changing ${OPT}`, "try again when it is done");
      rmSync(lock, { force: true }); // left by a tp that was killed
    }
  }
  try {
    return await change();
  } finally {
    rmSync(lock, { force: true });
  }
}

function isRunning(pid: number): boolean {
  if (!(pid > 0)) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return (error as { code?: string }).code === "EPERM";
  }
}

/** Installs a release. Returns false if it is there already. */
async function install(tag: string): Promise<boolean> {
  checkPaseoLink();
  if (installedTag() === tag && installedPaseo() !== undefined && readLink(PASEO_LINK) !== undefined) {
    // A tp from before tpui unpacked it without linking it.
    return !IS_WIN && linkUi();
  }
  const name = tarballName(tag);
  const bytes = await download(tag, name);
  mkdirSync(OPT, { recursive: true });
  const path = join(OPT, name);
  writeFileSync(path, bytes);
  note(`unpacking ${name}`);
  unpack(path, tag);
  rmSync(path, { force: true });
  return true;
}

/** Installs a tarball of `make dist`. Returns its tag. */
function installLocal(tarball: string): string {
  for (const file of [tarball, `${tarball}.sha256`]) if (!existsSync(file)) fail("not_found", `${file} does not exist`);
  const sum = readFileSync(`${tarball}.sha256`, "utf8").split(/\s/)[0];
  if (sha256(readFileSync(tarball)) !== sum) fail("checksum", `checksum mismatch for ${tarball}`, "build it again: make dist");
  const tag = `local:${basename(tarball)}`;
  unpack(tarball, tag);
  return tag;
}

/** Replaces the running tp with the release's. Returns false if they are the same. */
async function updateTp(tag: string): Promise<boolean> {
  const self = SELF;
  const name = `tp-${HOST}${EXE}`;
  const expected = await fetchSha256(tag, name);
  if (expected === sha256(readFileSync(self))) return false;
  const bytes = await download(tag, name, expected);
  writeFileSync(`${self}.new`, bytes);
  if (!IS_WIN) chmodSync(`${self}.new`, 0o755);
  if (IS_WIN) {
    const old = `${self}.old`;
    rmSync(old, { force: true });
    renameSync(self, old);
  }
  renameSync(`${self}.new`, self);
  return true;
}

/** Deletes the installation. Returns false if there was none. */
function remove(): boolean {
  const installed = existsSync(OPT);
  if (IS_WIN) {
    if (existsSync(PASEO_LINK) && readFileSync(PASEO_LINK, "utf8").includes(WIN_SHIM_MARKER)) {
      rmSync(PASEO_LINK);
    } else if (existsSync(PASEO_LINK)) {
      warn(`left ${PASEO_LINK}, not a turbopaseo shim`);
    }
  } else {
    const target = readLink(PASEO_LINK);
    if (target !== undefined && target.startsWith(OPT + "/")) rmSync(PASEO_LINK);
    else if (target !== undefined) warn(`left ${PASEO_LINK}, not a turbopaseo link`);
  }
  if (!IS_WIN) removeUi();
  rmSync(OPT, { recursive: true, force: true });
  return installed;
}

/** The installed Paseo, which need not be the one on PATH. */
function installedPaseo(): string | undefined {
  const binary = join(OPT, IS_WIN ? (currentRelease() ?? "") : "current", `paseo${EXE}`);
  return existsSync(binary) ? binary : undefined;
}

function neededPaseo(): string {
  return installedPaseo() ?? fail("not_found", "Paseo is not installed", "run: tp install");
}

function linkTarget(): string | null {
  const current = currentRelease();
  if (!IS_WIN) return readLink(PASEO_LINK) || null;
  return current !== undefined && existsSync(PASEO_LINK) ? join(OPT, current, "paseo.exe") : null;
}

function status(home: string[]): void {
  const binary = installedPaseo();
  const tag = binary === undefined ? null : (installedTag() ?? null);
  const path = binary === undefined ? null : join(OPT, currentRelease() ?? "current");
  const daemon = binary === undefined ? null : daemonStatus(binary, home);
  const target = linkTarget();
  const ui = join(OPT, "current", "tpui");
  const tpui = !IS_WIN && existsSync(ui) ? ui : null;
  const lines = [
    `tp: ${VERSION}`,
    binary === undefined ? `paseo: not installed in ${PREFIX}` : `paseo: ${tag} in ${path}`,
    `link: ${PASEO_LINK} -> ${target ?? "missing"}`,
  ];
  if (tpui !== null) lines.push(`tpui: ${readLink(UI_LINK) === tpui ? UI_LINK : tpui}`);
  if (daemon !== null) lines.push(daemonText(daemon));
  result({ tp_version: VERSION, tag, path, link: PASEO_LINK, link_target: target, tpui, daemon }, lines.join("\n"));
  if (binary === undefined) note("install it with: tp install");
  else if (!daemon?.running) note("start the daemon with: tp start");
}

async function run({ command, args, words }: Invocation): Promise<void> {
  const home = args.home === undefined ? [] : ["--home", args.home];
  const showDaemon = (daemon: ReturnType<typeof daemonStatus>, changed: boolean, text = "") => {
    result({ ...daemon, changed }, `${text}${daemonText(daemon)}`);
  };
  switch (command) {
    case "install": {
      const { tarball } = args;
      const tag = tarball === undefined ? await latestTag() : `local:${basename(tarball)}`;
      const changed = await locked(async () => (tarball === undefined ? install(tag) : installLocal(tarball) === tag));
      const path = join(OPT, currentRelease() ?? "current");
      result({ tag, path, changed }, changed ? `installed Paseo ${tag} in ${path}` : `Paseo ${tag} is installed already`);
      if (changed && existsSync(join(OPT, "current", "tpui"))) note("open the desktop client: tpui");
      if (changed) note("start the daemon with tp start, or switch a running daemon with tp restart");
      return;
    }
    case "update": {
      const tag = await latestTag();
      checkPaseoLink();
      // The new tp installs its release, as this one may not know all of it.
      const tpChanged = process.env.TP_UPDATED === tag;
      if (!tpChanged && (await locked(() => updateTp(tag)))) {
        const env = { ...process.env, TP_UPDATED: tag };
        const next = spawnSync(SELF, process.argv.slice(2), { stdio: "inherit", env });
        if (next.status === null) fail("io", `cannot run the new ${SELF}`, "run it again: tp update");
        process.exit(next.status);
      }
      const paseoChanged = await locked(() => install(tag));
      const line = (name: string, changed: boolean) => `${name} ${changed ? "updated to" : "is up to date:"} ${tag}`;
      result(
        { tag, tp_changed: tpChanged, paseo_changed: paseoChanged, changed: tpChanged || paseoChanged },
        `${line("tp", tpChanged)}\n${line("Paseo", paseoChanged)}`,
      );
      if (paseoChanged) note("switch a running daemon to the update with tp restart");
      return;
    }
    case "remove": {
      const changed = await locked(async () => remove());
      result({ path: OPT, changed }, changed ? `removed ${OPT}; ~/.paseo and tp stay` : `nothing to remove in ${OPT}`);
      return;
    }
    case "status":
      return status(home);
    case "start": {
      const { changed, daemon } = start(neededPaseo(), home);
      return showDaemon(daemon, changed, changed ? "" : "already running, with the limits it started with\n");
    }
    case "stop": {
      const { changed, daemon } = stop(neededPaseo(), home);
      return showDaemon(daemon, changed, changed ? "stopped\n" : "");
    }
    case "restart":
      return locked(async () => {
        const daemon = restart(neededPaseo(), home);
        showDaemon(daemon, true);
      });
    case "config list": {
      const saved = savedConfig();
      const items = Object.keys(SETTINGS).map((name) => settingRow(name, saved));
      const text = items.map((item) => {
        const value = saved[item.name] ?? `${item.value} (default)`;
        return `${item.name.padEnd(8)} ${value.padEnd(15)} ${item.description}`;
      });
      result({ items, path: CONFIG }, text.join("\n"));
      note(`\nchange one: tp config set memory 16G; saved in ${CONFIG}`);
      return;
    }
    case "config get":
    case "config set":
    case "config unset": {
      const name = args.name!;
      checkSetting(name);
      if (command === "config get") {
        const row = settingRow(name, savedConfig());
        return result(row, row.value);
      }
      const changed = saveSetting(name, command === "config set" ? args.value : undefined);
      const row = settingRow(name, savedConfig());
      result({ ...row, changed }, `${name}: ${row.value}`);
      if (changed) note("a running daemon keeps its limits until: tp restart");
      return;
    }
    case "schema":
      return console.log(JSON.stringify(schema(words), null, 2));
    case "help":
      return console.log(help(words, PREFIX));
    case "version":
      return console.log(VERSION);
  }
}

try {
  await run(parse(process.argv.slice(2)));
} catch (error) {
  report(error);
}
