// tp: installs, updates and removes turbopaseo's native Paseo from GitHub releases, and runs its daemon.
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  realpathSync,
  statSync,
  readlinkSync,
  renameSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { homedir } from "node:os";
import { basename, dirname, join, resolve, sep } from "node:path";
import { checkSetting, help, note, parse, progress, REPO, report, result, schema, warn } from "./cli.ts";
import type { Invocation } from "./cli.ts";
import { daemonStatus, daemonText, observeDaemon, restart, start, stop } from "./daemon.ts";
import type { Reply } from "./daemon.ts";
import { daemonConfig, daemonHome, listenOwnership, logs, processExecutable } from "./diagnostics.ts";
import { fail } from "./errors.ts";
import { flushFile, flushTree, replaceFile, replaceLink } from "./files.ts";
import { defaultMigrateContext, emitMigrateReport, runMigrate } from "./migrate.ts";
import { CONFIG, DAEMON_SETTINGS, MOUNTS, normalizeDaemonSetting, saveSetting, savedConfig, SETTINGS, settingRow } from "./settings.ts";
import type { DaemonSettingName } from "./settings.ts";
import { VERSION } from "./version.ts";

// Not api.github.com, which allows 60 anonymous requests an hour per address. Overridable so a
// mirror or a test server can stand in.
const RELEASES = `${process.env.TP_GITHUB ?? "https://github.com"}/${REPO}/releases`;
const PREFIX = resolve(process.env.TP_PREFIX ?? join(homedir(), ".local"));
/** Download idle timeout. */
const STALL_MS = 30_000;
/** Read at the start: Linux reports another path once an update has replaced the file. */
const SELF = process.execPath;
const OPT = join(PREFIX, "opt", "turbopaseo");
const BIN = join(PREFIX, "bin");
const IS_WIN = process.platform === "win32";
const EXE = IS_WIN ? ".exe" : "";
const OS_NAME = IS_WIN ? "windows" : process.platform;
const HOST = `${OS_NAME}-${process.arch}`;
/** The daemon and its command line, one file that unpacks itself. */
const PASEO_FILE = `paseo-tp-${HOST}${EXE}`;
/** The desktop client, for Linux only. The one for macOS is a disk image. */
const UI_FILE = HOST === "linux-x64" ? `tpui-${HOST}` : undefined;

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

/** Tag from the latest release redirect. */
async function latestTag(): Promise<string> {
  const url = `${RELEASES}/latest`;
  const response = await get(url, "manual");
  const tag = /\/releases\/tag\/([\w.-]+)$/.exec(response.headers.get("location") ?? "")?.[1];
  if (tag === undefined) fail("not_found", `${url}: no release found (HTTP ${response.status})`);
  return tag;
}

function sha256(bytes: Uint8Array): string {
  return createHash("sha256").update(bytes).digest("hex");
}

/** Downloads a release file and verifies its adjacent `<name>.sha256`. */
async function fetchSha256(tag: string, name: string): Promise<string> {
  const url = `${RELEASES}/download/${tag}/${name}.sha256`;
  return (await (await get(url)).text()).split(/\s/)[0];
}

async function download(tag: string, name: string, prechecked?: string): Promise<Uint8Array> {
  const expected = prechecked ?? (await fetchSha256(tag, name));
  return fetchChecked(`${RELEASES}/download/${tag}/${name}`, `${name} from ${tag}`, expected);
}

async function fetchChecked(url: string, what: string, expected: string): Promise<Uint8Array> {
  const stall = new AbortController();
  let timer = setTimeout(() => stall.abort(), STALL_MS);
  const chunks: Uint8Array[] = [];
  let done = 0;
  try {
    const response = await get(url, "follow", stall.signal);
    const total = Number(response.headers.get("content-length"));
    const label = `downloading ${what}${total > 0 ? ` (${(total / 1024 ** 2).toFixed(1)} MB)` : ""}`;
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
  if (sha256(bytes) !== expected) fail("checksum", `checksum mismatch for ${what}`, "try again");
  return bytes;
}

function readLink(path: string): string | undefined {
  try {
    return lstatSync(path).isSymbolicLink() ? readlinkSync(path) : "";
  } catch {
    return undefined; // missing
  }
}

function readTag(path: string): string | undefined {
  return existsSync(path) ? readFileSync(path, "utf8").trim() : undefined;
}

function installedTag(): string | undefined {
  const current = currentRelease();
  if (!current) return undefined;
  return readTag(join(OPT, current, ".tp-tag")) ?? readTag(join(OPT, "release"));
}

const PASEO_BIN = `paseo-tp${EXE}`;
const LEGACY_BIN = `paseo${EXE}`;
const PASEO_LINK = join(BIN, IS_WIN ? "paseo-tp.cmd" : "paseo-tp");
/** A second name for the same program. Left alone if another Paseo has it. */
const ALIAS_LINK = join(BIN, IS_WIN ? "paseo.cmd" : "paseo");
const WIN_SHIM_MARKER = "REM turbopaseo";

const UI_LINK = join(BIN, "tpui");
const UI_ENTRY = join(PREFIX, "share", "applications", "tpui.desktop");
const UI_MARKER = "X-Turbopaseo-Managed=true";

function currentRelease(): string | undefined {
  const cur = join(OPT, "current");
  const name = IS_WIN ? readTag(cur) : readLink(cur);
  return name && name !== "." && name !== ".." && basename(name) === name ? name : undefined;
}

/** Retained releases and local builds can predate the native CLI rename. */
function releaseBinary(directory: string): string | undefined {
  for (const name of [PASEO_BIN, LEGACY_BIN]) {
    const file = join(directory, name);
    if (existsSync(file)) return file;
  }
  return undefined;
}

/** Returns undefined for a missing launcher and an empty string for one tp does not own. */
function launcherTarget(link: string): string | undefined {
  const target = readLink(link);
  if (target === undefined) return undefined;
  if (!IS_WIN) {
    return [PASEO_BIN, LEGACY_BIN].some((name) => target === join(OPT, "current", name)) ? target : "";
  }
  if (target !== "" || !lstatSync(link).isFile()) return "";
  const text = readFileSync(link, "utf8");
  const path = /^@echo off\r\nREM turbopaseo\r\n"([^"]+)" %\*\r\n$/.exec(text)?.[1];
  if (!path || dirname(dirname(path)) !== OPT) return "";
  return [PASEO_BIN, LEGACY_BIN].includes(basename(path)) ? path : "";
}

function checkPaseoLink(): void {
  if (launcherTarget(PASEO_LINK) === "") {
    fail("conflict", `${PASEO_LINK} exists and is not a turbopaseo link`, "move it away first");
  }
}

function linkPaseo(): boolean {
  const binary = neededPaseo();
  let changed = false;
  for (const link of [PASEO_LINK, ALIAS_LINK]) {
    const target = launcherTarget(link);
    if (target === binary) continue;
    if (target === "") {
      warn(`left ${link}, not a turbopaseo link; the installed Paseo is ${PASEO_LINK}`);
      continue;
    }
    mkdirSync(BIN, { recursive: true });
    if (IS_WIN) replaceFile(link, `@echo off\r\n${WIN_SHIM_MARKER}\r\n"${binary}" %*\r\n`);
    else replaceLink(binary, link);
    changed = true;
  }
  return changed;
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
    replaceLink(target, UI_LINK);
  }
  if (old === undefined || old.includes(UI_MARKER)) {
    mkdirSync(dirname(UI_ENTRY), { recursive: true });
    replaceFile(UI_ENTRY, entry);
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

/** Makes a release from the files that `put` writes into the folder it is given, and makes it current. */
async function unpack(tag: string, put: (folder: string) => Promise<void>): Promise<void> {
  checkPaseoLink();
  const stage = join(OPT, ".stage");
  rmSync(stage, { recursive: true, force: true });
  mkdirSync(stage, { recursive: true });
  await put(stage);
  const file = join(stage, PASEO_FILE);
  const files = join(stage, "files");
  if (!IS_WIN) chmodSync(file, 0o755);
  note(`unpacking ${PASEO_FILE}`);
  const run = spawnSync(file, [`--unpack=${files}`], { stdio: ["ignore", "ignore", "inherit"] });
  if (run.status !== 0) fail("io", `${PASEO_FILE} could not unpack itself`);
  if (!releaseBinary(files)) fail("not_found", `${PASEO_FILE} holds no ${PASEO_BIN}`);
  if (UI_FILE !== undefined && existsSync(join(stage, UI_FILE))) unpackUi(join(stage, UI_FILE), files);
  const { version } = JSON.parse(readFileSync(join(files, "package.json"), "utf8")) as { version: string };
  if (!/^[\w.-]+$/.test(version)) fail("parse", `${PASEO_FILE} has no usable version`);
  await fetchTranscribe(files);
  // Running daemons can still load files from their original release directory.
  const name = `paseo-${version}-porffor-${HOST}`;
  let release = name;
  for (let revision = 2; existsSync(join(OPT, release)); revision++) release = `${name}-${revision}`;
  writeFileSync(join(files, ".tp-tag"), `${tag}\n`);
  flushTree(files);
  renameSync(files, join(OPT, release));
  rmSync(stage, { recursive: true, force: true });
  activateRelease(release);
}

function extract(file: string, into: string, ...flags: string[]): void {
  // tar(1): the runtime has no tar or gzip reader. On Windows prefer System32 bsdtar over MSYS GNU tar.
  const winTar = IS_WIN ? join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe") : "";
  const tarBin = IS_WIN && existsSync(winTar) ? winTar : "tar";
  const tar = spawnSync(tarBin, ["-xzf", file, "-C", into, ...flags], { stdio: ["ignore", "ignore", "inherit"] });
  if (tar.status !== 0) fail("io", `tar failed on ${file}`);
}

/** The precompiled transcribe.cpp library that the release names for this platform. */
async function fetchTranscribe(release: string): Promise<void> {
  const manifest = join(release, "transcribe.json");
  const folder = join(release, "transcribe");
  if (!existsSync(manifest) || existsSync(folder)) return;
  const archive = join(release, "transcribe.tar.gz");
  // Filled under another name, as a folder that is there counts as complete.
  const partial = `${folder}.partial`;
  try {
    const { version, url, sha256: expected } = JSON.parse(readFileSync(manifest, "utf8"));
    writeFileSync(archive, await fetchChecked(url, `transcribe.cpp ${version}`, expected));
    rmSync(partial, { recursive: true, force: true });
    mkdirSync(partial);
    extract(archive, partial, "--strip-components=1");
    flushTree(partial);
    renameSync(partial, folder);
  } catch (error) {
    // Only the GGUF speech models need it, so the rest of the release is installed without it.
    warn(`${(error as Error).message}. GGUF speech models will not work until "tp install" fetches transcribe.cpp`);
    rmSync(partial, { recursive: true, force: true });
  } finally {
    rmSync(archive, { force: true });
  }
}

/** Puts tpui, its menu entry, icon and licenses among the files. Paseo works without them. */
function unpackUi(file: string, files: string): void {
  const target = join(files, "tpui");
  renameSync(file, target);
  chmodSync(target, 0o755);
  if (spawnSync(target, ["desktop-files", files], { stdio: "ignore" }).status === 0) return;
  rmSync(target);
  warn("left out tpui, which does not run here: it needs glibc 2.28 or newer");
}

function activateRelease(release: string): void {
  checkPaseoLink();
  const previous = currentRelease();
  const previousTag = installedTag();
  if (previous && previousTag && !existsSync(join(OPT, previous, ".tp-tag"))) {
    replaceFile(join(OPT, previous, ".tp-tag"), `${previousTag}\n`);
  }
  if (IS_WIN) replaceFile(join(OPT, "current"), `${release}\n`);
  else replaceLink(release, join(OPT, "current"));
  if (previous) replaceFile(join(OPT, "previous"), `${previous}\n`);
  const tag = readTag(join(OPT, release, ".tp-tag"));
  const record = join(OPT, "release");
  if (tag === undefined) rmSync(record, { force: true });
  else replaceFile(record, `${tag}\n`);
  linkPaseo();
  if (!IS_WIN) linkUi();
}

function acquireInstallLock(): string {
  const lock = join(PREFIX, "opt", ".turbopaseo.lock");
  mkdirSync(dirname(lock), { recursive: true });
  for (let attempt = 0; ; attempt++) {
    try {
      writeFileSync(lock, String(process.pid), { flag: "wx" });
      return lock;
    } catch (error) {
      if ((error as { code?: string }).code !== "EEXIST") throw error;
      const owner = Number(readFileSync(lock, "utf8"));
      if (attempt > 0 || !Number.isSafeInteger(owner) || owner <= 0 || isRunning(owner)) fail("locked", `another tp (PID ${owner}) is changing ${OPT}`, "try again when it is done");
      rmSync(lock, { force: true }); // left by a tp that was killed
    }
  }
}

function lockedSync<T>(change: () => T): T {
  const lock = acquireInstallLock();
  try {
    return change();
  } finally {
    rmSync(lock, { force: true });
  }
}

/** Serializes installation changes across tp processes. */
async function locked<T>(change: () => Promise<T>): Promise<T> {
  const lock = acquireInstallLock();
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

/** Installs a release. Returns false if already installed. */
async function install(tag: string): Promise<boolean> {
  checkPaseoLink();
  if (installedTag() === tag && installedPaseo() !== undefined) {
    await fetchTranscribe(join(OPT, currentRelease()!));
    const linked = linkPaseo();
    return (!IS_WIN && linkUi()) || linked;
  }
  await unpack(tag, async (folder) => {
    for (const name of UI_FILE === undefined ? [PASEO_FILE] : [PASEO_FILE, UI_FILE]) {
      writeFileSync(join(folder, name), await download(tag, name));
    }
  });
  return true;
}

/** Installs the files of `make dist`: a paseo-tp, and the tpui beside it if there is one. Returns their tag. */
async function installLocal(file: string): Promise<string> {
  const ui = UI_FILE === undefined ? undefined : join(dirname(file), UI_FILE);
  const files = ui !== undefined && existsSync(ui) ? [file, ui] : [file];
  for (const path of files) {
    for (const needed of [path, `${path}.sha256`]) if (!existsSync(needed)) fail("not_found", `${needed} does not exist`);
    const sum = readFileSync(`${path}.sha256`, "utf8").split(/\s/)[0];
    if (sha256(readFileSync(path)) !== sum) fail("checksum", `checksum mismatch for ${path}`, "build it again: make dist");
  }
  const tag = `local:${basename(file)}`;
  await unpack(tag, async (folder) => {
    copyFileSync(file, join(folder, PASEO_FILE));
    if (files.length > 1) copyFileSync(files[1], join(folder, UI_FILE!));
  });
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
  flushFile(`${self}.new`);
  if (!IS_WIN) {
    chmodSync(`${self}.new`, 0o755);
    renameSync(`${self}.new`, self);
    return true;
  }
  const old = `${self}.old`;
  rmSync(old, { force: true });
  renameSync(self, old);
  try {
    renameSync(`${self}.new`, self);
  } catch (error) {
    renameSync(old, self);
    throw error;
  }
  return true;
}

/** Deletes the installation. Returns false if absent. */
function remove(): boolean {
  const installed = existsSync(OPT);
  for (const link of [PASEO_LINK, ALIAS_LINK]) {
    const target = launcherTarget(link);
    if (target) rmSync(link);
    else if (target === "") warn(`left ${link}, not a turbopaseo link`);
  }
  if (!IS_WIN) removeUi();
  rmSync(OPT, { recursive: true, force: true });
  return installed;
}

/** The installed Paseo, which need not be the one on PATH. */
function installedPaseo(): string | undefined {
  return releaseBinary(join(OPT, IS_WIN ? (currentRelease() ?? "") : "current"));
}

function neededPaseo(): string {
  return installedPaseo() ?? fail("not_found", "Paseo is not installed", "run: tp install");
}

function releases() {
  const current = currentRelease();
  const previous = readTag(join(OPT, "previous"));
  const dirs = existsSync(OPT) ? readdirSync(OPT) : [];
  const items = dirs.flatMap((directory) => {
    if (directory.startsWith(".") || directory === "current") return [];
    const path = join(OPT, directory);
    const info = lstatSync(path);
    if (!info.isDirectory() || !releaseBinary(path)) return [];
    const active = directory === current;
    const tag = (active ? installedTag() : readTag(join(path, ".tp-tag"))) ?? null;
    if (!active && tag === null && !/^paseo-.+-porffor-[\w-]+$/.test(directory)) return [];
    return [{ directory, tag, active, rollback: false, time: info.mtimeMs }];
  }).sort((a, b) => b.time - a.time || b.directory.localeCompare(a.directory));
  const retained = items.filter((item) => !item.active);
  const fallback = retained.find((item) => item.directory === previous) ?? retained[0];
  if (fallback) fallback.rollback = true;
  return items.map(({ time, ...item }) => item);
}

function executableRelease(executable: string, root: string): string | undefined {
  const prefix = root + sep;
  if (!executable.startsWith(prefix)) return undefined;
  const [directory, child] = executable.slice(prefix.length).split(sep);
  return child ? directory : undefined;
}

function prune(dryRun: boolean): void {
  const candidates = releases().filter((item) => !item.active && !item.rollback);
  if (candidates.length && process.platform !== "linux") {
    fail("unsupported", "release cleanup requires Linux process inspection");
  }
  const inUse = new Set<string>();
  if (candidates.length) {
    const root = realpathSync(OPT);
    for (const entry of readdirSync("/proc")) {
      if (!/^\d+$/.test(entry)) continue;
      const executable = processExecutable(Number(entry));
      if (executable) {
        const release = executableRelease(executable, root);
        if (release) inUse.add(release);
        continue;
      }
      const path = `/proc/${entry}/stat`;
      try {
        const state = /^\d+ \(.*\) (\S)/.exec(readFileSync(path, "utf8"))?.[1];
        if (state && !["Z", "X", "I"].includes(state) && statSync(path).uid === process.getuid?.()) {
          fail("unsupported", `cannot inspect process ${entry}; release usage is unknown`);
        }
      } catch (error) {
        if ((error as { code?: string }).code !== "ENOENT") throw error;
      }
    }
  }
  const items = candidates.filter((item) => !inUse.has(item.directory));
  if (!dryRun) for (const item of items) rmSync(join(OPT, item.directory), { recursive: true });
  const action = dryRun ? "would remove" : "removed";
  const text = items.map(({ directory }) => `${action} ${directory}`).join("\n");
  result({ dry_run: dryRun, items, changed: !dryRun && items.length > 0 }, text || "no releases eligible for cleanup");
}

function doctor(home: string, flags: string[]): void {
  const config = daemonConfig(home);
  const issues: string[] = config.configError ? [config.configError] : [];
  const binary = installedPaseo();
  let observed: ReturnType<typeof observeDaemon> | undefined;
  if (binary === undefined) issues.push("Paseo is not installed");
  else {
    try {
      observed = observeDaemon(binary, flags);
    } catch {
      issues.push("could not read the daemon status");
    }
    for (const link of [PASEO_LINK, ALIAS_LINK]) {
      const target = launcherTarget(link);
      if (target === binary || (link === ALIAS_LINK && target === "")) continue;
      issues.push(`Paseo launcher missing, broken or points outside this release: ${link}`);
    }
    if (!IS_WIN && existsSync(join(OPT, "current", "tpui")) && !existsSync(UI_LINK)) {
      issues.push(`desktop launcher missing or broken: ${UI_LINK}`);
    }
    if (!IS_WIN && existsSync(join(OPT, "current", "tpui.desktop")) && !existsSync(UI_ENTRY)) {
      issues.push(`desktop menu entry missing: ${UI_ENTRY}`);
    }
  }
  const daemon = observed?.daemon ?? null;
  const pid = daemon?.pid ?? null;
  const endpoint = daemon?.listen ?? config.endpoint;
  const executable = pid === null ? null : processExecutable(pid);
  const runningRelease = executable && existsSync(OPT) ? executableRelease(executable, realpathSync(OPT)) : undefined;
  if (observed?.desktop || (executable && runningRelease === undefined)) issues.push("daemon belongs to another installation");
  else if (runningRelease && runningRelease !== currentRelease()) issues.push(`daemon is running ${runningRelease}; run tp restart to switch releases`);
  const listener = listenOwnership(endpoint, pid, observed?.worker ?? null);
  if (listener === "occupied") issues.push(observed ? "the configured port is already in use" : "the configured port has a listener");
  if (listener === "unverified") issues.push("could not confirm all listeners on the port belong to this daemon");
  if (observed?.connection === "unreachable") issues.push("the daemon endpoint is unreachable");
  if (pid !== null && daemon?.listen === null) issues.push("the daemon has not published a ready endpoint");
  if (
    process.platform === "linux" &&
    pid !== null &&
    config.workspaceSandbox?.mode === "cgroup" &&
    daemon?.limits?.workspaces_active === null
  ) {
    issues.push("workspace-sandbox is set to cgroup, but the running daemon has no delegated workspaces cgroup; run tp restart");
  }
  const tag = binary === undefined ? null : installedTag() ?? null;
  result({ prefix: PREFIX, tag, home, endpoint, configured_endpoint: config.endpoint, daemon, executable, listener, issues }, [
    `prefix: ${PREFIX}`, `release: ${tag ?? currentRelease() ?? "none"}`, `home: ${home}`,
    `configured endpoint: ${config.endpoint}`, `target endpoint: ${endpoint}`,
    `listener ownership: ${listener}`, `daemon executable: ${executable ?? "unknown"}`,
    ...(daemon ? [daemonText(daemon)] : []), ...issues,
  ].join("\n"));
}

function status(home: string[]): void {
  const binary = installedPaseo();
  const tag = binary === undefined ? null : (installedTag() ?? null);
  const path = binary === undefined ? null : join(OPT, currentRelease() ?? "current");
  const daemon = binary === undefined ? null : daemonStatus(binary, home);
  const target = launcherTarget(PASEO_LINK) || null;
  const ui = join(OPT, "current", "tpui");
  const tpui = !IS_WIN && existsSync(ui) ? ui : null;
  const lines = [
    `tp: ${VERSION}`,
    binary === undefined ? `paseo-tp: not installed in ${PREFIX}` : `paseo-tp: ${tag} in ${path}`,
    `link: ${PASEO_LINK} -> ${target ?? "missing"}`,
  ];
  if (tpui !== null) lines.push(`tpui: ${readLink(UI_LINK) === tpui ? UI_LINK : tpui}`);
  if (daemon !== null) lines.push(daemonText(daemon));
  result({ tp_version: VERSION, tag, path, link: PASEO_LINK, link_target: target, tpui, daemon }, lines.join("\n"));
  if (binary === undefined) note("install it with: tp install");
  else if (!daemon?.running) note("start the daemon with: tp start");
}

function daemonSetting(name: DaemonSettingName, directory: string) {
  const { useUgit, worktreesRoot, workspaceSandbox, configError } = daemonConfig(directory);
  if (configError) fail("parse", configError);
  const { path, ...setting } = DAEMON_SETTINGS[name];
  let configured: string | undefined;
  if (name === "ugit") {
    configured = typeof useUgit === "boolean" ? String(useUgit) : undefined;
  } else if (name === "worktrees-root") {
    configured = typeof worktreesRoot === "string" ? worktreesRoot.trim() : undefined;
  } else if (name === "workspace-sandbox") {
    configured = typeof workspaceSandbox?.mode === "string" ? workspaceSandbox.mode.trim() : undefined;
  } else if (name === "workspace-memory") {
    configured = typeof workspaceSandbox?.memory === "string" ? workspaceSandbox.memory.trim() : undefined;
  } else if (name === "workspace-swap") {
    configured = typeof workspaceSandbox?.swap === "string" ? workspaceSandbox.swap.trim() : undefined;
  } else if (name === "workspace-cpu") {
    configured = typeof workspaceSandbox?.cpu === "string" ? workspaceSandbox.cpu.trim() : undefined;
  } else if (name === "workspace-tasks") {
    configured = typeof workspaceSandbox?.tasks === "number" ? String(workspaceSandbox.tasks) : undefined;
  }
  return { ...setting, value: configured || setting.default };
}

function saveDaemonSetting(name: DaemonSettingName, value: string, home: string[]): void {
  const setting = DAEMON_SETTINGS[name];
  const args = value === setting.default ? ["unset", setting.path] : ["set", setting.path, value];
  const stringSettings: DaemonSettingName[] = [
    "worktrees-root",
    "workspace-sandbox",
    "workspace-memory",
    "workspace-swap",
    "workspace-cpu",
  ];
  if (args[0] === "set" && stringSettings.includes(name)) args.push("--string");
  const run = spawnSync(installedPaseo() ?? "paseo-tp", ["daemon", "config", ...args, ...home, "--json"],
    { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
  if (run.status !== 0) {
    let detail = run.error?.message ?? (run.stderr || run.stdout || "").trim();
    try {
      const reply = JSON.parse(detail);
      if (typeof reply.error?.message === "string") detail = reply.error.message;
    } catch {
      // Keep plain-text errors from Paseo.
    }
    fail("daemon", `could not update ${name}${detail ? `: ${detail}` : ""}`);
  }
  const reply = JSON.parse(run.stdout ?? "{}");
  if (reply.applied === false && typeof reply.message === "string") note(reply.message);
  if (name === "worktrees-root") note("restart the daemon to use the new worktree directory");
}

async function run({ command, args, words }: Invocation): Promise<void> {
  const directory = daemonHome(args.home);
  const home = ["--home", directory];
  switch (command) {
    case "install": {
      const { file } = args;
      const tag = file === undefined ? await latestTag() : `local:${basename(file)}`;
      const changed = await locked(async () => (file === undefined ? install(tag) : (await installLocal(file)) === tag));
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
    case "doctor":
      return doctor(directory, home);
    case "migrate": {
      const fix = args.fix === "true" || args.apply === "true";
      const yes = args.yes === "true";
      const dryRun = args["dry-run"] === "true";
      const includeDaemon = args["include-daemon"] === "true";
      const installService = args["install-service"] === "true";
      const ctx = defaultMigrateContext(PREFIX, directory, SELF, VERSION);
      ctx.withLock = lockedSync;
      const migrateReport = await runMigrate(ctx, { fix, yes, dryRun, includeDaemon, installService });
      emitMigrateReport(migrateReport);
      return;
    }
    case "logs": {
      const config = daemonConfig(directory);
      if (config.configError) warn(config.configError);
      return logs(config.logPath, Number(args.lines ?? 100), args.follow === "true");
    }
    case "releases": {
      const items = releases();
      const text = items.map((item) => [
        item.directory, item.tag, item.active ? "(active)" : item.rollback ? "(rollback)" : null,
      ].filter(Boolean).join(" ")).join("\n");
      return result({ items }, text || "no retained releases");
    }
    case "rollback":
      return locked(async () => {
        const items = releases();
        const item = args.tag === undefined
          ? items.find((release) => release.rollback)
          : items.find((release) => release.directory === args.tag) ??
            items.find((release) => release.tag === args.tag && release.active) ??
            items.find((release) => release.tag === args.tag);
        if (!item) fail("not_found", args.tag ? `no retained release matches ${args.tag}` : "no previous release", "see: tp releases");
        if (!item.active) {
          activateRelease(item.directory);
          note("switch a running daemon with tp restart");
        }
        return result({ ...item, active: true, rollback: false, changed: !item.active }, `active release: ${item.tag ?? item.directory}`);
      });
    case "prune":
      if (args["dry-run"]) return prune(true);
      return locked(async () => prune(false));
    case "start":
    case "stop":
    case "restart":
      return locked(async () => {
        const binary = neededPaseo();
        let endpoint = daemonConfig(directory).endpoint;
        const reportTarget = () => note(`target: ${directory} (${endpoint})`);
        const check = ({ pid, listen, desktopManaged }: Reply) => {
          endpoint = listen ?? endpoint;
          reportTarget();
          const executable = pid === null ? null : processExecutable(pid);
          if (!args.force && (desktopManaged || (executable && !executableRelease(executable, realpathSync(OPT))))) {
            fail("conflict", `daemon PID ${pid} for ${directory} belongs to another installation`, `review tp doctor first; use tp ${command} --force to proceed`);
          }
        };
        if (command === "start") reportTarget();
        const { daemon, changed } = command === "start" ? start(binary, home)
          : command === "stop" ? stop(binary, home, check)
          : { daemon: restart(binary, home, check), changed: true };
        endpoint = daemon.listen ?? endpoint;
        return result({ ...daemon, home: directory, endpoint, changed }, `home: ${directory}\nendpoint: ${endpoint}\n${daemonText(daemon)}`);
      });
    case "config list": {
      const saved = savedConfig();
      const items = [...Object.keys(SETTINGS).map((name) => settingRow(name, saved)), ...Object.keys(DAEMON_SETTINGS).map((name) => daemonSetting(name as DaemonSettingName, directory))];
      const text = items.map((item) => {
        const value = item.value === item.default ? `${item.value} (default)` : item.value;
        return `${item.name.padEnd(18)} ${value.padEnd(15)} ${item.description}`;
      });
      result({ items, path: CONFIG }, text.join("\n"));
      note("\nchange a setting with tp config set");
      return;
    }
    case "config get":
    case "config set":
    case "config unset": {
      const name = args.name!;
      checkSetting(name);
      if (Object.hasOwn(DAEMON_SETTINGS, name)) {
        const setting = name as DaemonSettingName;
        const row = daemonSetting(setting, directory);
        if (command === "config get") return result(row, row.value);
        const value = command === "config set" ? normalizeDaemonSetting(setting, args.value!) : row.default;
        const changed = value !== row.value;
        if (changed) saveDaemonSetting(setting, value, home);
        return result({ ...row, value, changed }, `${name}: ${value}`);
      }
      if (command === "config get") {
        const row = settingRow(name, savedConfig());
        return result(row, row.value);
      }
      const changed = saveSetting(name, command === "config set" ? args.value : undefined);
      const row = settingRow(name, savedConfig());
      result({ ...row, changed }, `${name}: ${row.value}`);
      if (changed) note(Object.hasOwn(MOUNTS, name)
        ? "apply the mount to the daemon and terminal workers with tp stop followed by tp start"
        : "a running daemon keeps its limits until: tp restart");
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
