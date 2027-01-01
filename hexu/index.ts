// hexu: installs, updates and removes hexu's native Paseo from GitHub releases, and runs its daemon.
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
import registerLinux from "../native/hexu-ui/install/register-linux.sh" with { type: "text" };
import registerWindows from "../native/hexu-ui/install/register-windows.ps1" with { type: "text" };
import { homedir } from "node:os";
import { basename, dirname, join, resolve, sep } from "node:path";
import { checkSetting, help, note, outputFormat, pairArgs, parse, progress, REPO, report, result, schema, warn } from "./cli.ts";
import type { Invocation } from "./cli.ts";
import { computerUsePrerequisites, computerUseText } from "./computer-use.ts";
import { watchCrashes } from "./crash.ts";
import { daemonText, observeDaemon, reload, restart, start, stop } from "./daemon.ts";
import type { Reply } from "./daemon.ts";
import { daemonConfig, daemonHome, listenOwnership, logs, outdatedSkills, processExecutable } from "./diagnostics.ts";
import { fail, HexuError } from "./errors.ts";
import { streamEvents } from "./events.ts";
import { acquireLockFile, flushDir, flushTree, replaceFile, replaceLink } from "./files.ts";
import type { LockHandle } from "./files.ts";
import { defaultMigrateContext, emitMigrateReport, runMigrate } from "./migrate.ts";
import { homeLink, isLink, linkedHome, linkHome } from "./paseo-home.ts";
import { isUnmigratedExistingPaseoHome, syncBundledPlugins } from "./plugins.ts";
import type { SyncBundledPluginsResult } from "./plugins.ts";
import { CONFIG, DAEMON_SETTINGS, MOUNTS, normalizeDaemonSetting, saveSetting, savedConfig, SETTINGS, settingRow } from "./settings.ts";
import type { DaemonSettingName } from "./settings.ts";
import {
  defaultSshContext,
  formatSshConnectText,
  formatSshListText,
  parseSshConfig,
  runSshConnect,
} from "./ssh.ts";
import {
  buildDaemonStatusDetail,
  detectServiceStatus,
  formatStatusText,
  installationMismatch,
  readReleaseVersion,
  standardPaseoWarning,
} from "./status.ts";
import type { StatusReport } from "./status.ts";
import { readLocalDaemonPidInfo } from "./ws-client.ts";
import { termAttach, termCapture, termKill, termList, termRun, termSend, termWait } from "./term.ts";
import {
  buildUpdateCheckReport,
  detectInstalledUi,
  formatUpdateCheckText,
  isNewerTag,
  MAC_APP_EXECUTABLE,
  MAC_APP_NAME,
  macAppTarget,
  newerHexuRelease,
  normalizeUpdateTarget,
  replaceExecutable,
  replaceHexu,
  resolveReleaseTags,
  sha256File,
  uiAssetSpec,
  windowsShimText,
  windowsUiShimTarget,
} from "./updates.ts";
import type { GitHubRelease, InstalledUi, UiAssetSpec } from "./updates.ts";
import { VERSION } from "./version.ts";

// Overridable via HEXU_GITHUB so a mirror or test server can stand in for GitHub and its API.
const GITHUB_BASE = (process.env.HEXU_GITHUB ?? "https://github.com").replace(/\/+$/, "");
const API_BASE = GITHUB_BASE === "https://github.com" ? "https://api.github.com" : GITHUB_BASE;
const RELEASES = `${GITHUB_BASE}/${REPO}/releases`;
const PREFIX = resolve(process.env.HEXU_PREFIX ?? join(homedir(), ".local"));
/** Download idle timeout. */
const STALL_MS = 30_000;
const CHECK_REQUEST_MS = 4_000;
/** Read at the start: Linux reports another path once an update has replaced the file. */
const SELF = process.execPath;
const OPT = join(PREFIX, "opt", "hexu");
const BIN = join(PREFIX, "bin");
const IS_WIN = process.platform === "win32";
const EXE = IS_WIN ? ".exe" : "";
const OS_NAME = IS_WIN ? "windows" : process.platform;
const HOST = `${OS_NAME}-${process.arch}`;
/** The daemon and its command line, one file that unpacks itself. */
const PASEO_FILE = `hexud-${HOST}${EXE}`;
const HEXU_FILE = `hexu-${HOST}${EXE}`;
const HOME_DIR = homedir();

function resolveUiSpec(preferAppImage: boolean): UiAssetSpec | undefined {
  if (preferAppImage && HOST !== "linux-x64") {
    fail("unsupported", "--appimage is supported on Linux x64 only");
  }
  return uiAssetSpec(HOST, preferAppImage);
}

function installedUi(): InstalledUi | undefined {
  return detectInstalledUi({
    host: HOST,
    prefix: PREFIX,
    homeDir: HOME_DIR,
    currentRelease: currentRelease(),
    currentTag: installedTag(),
    envAppImagePath: process.env.HEXU_APPIMAGE_PATH,
  });
}

function preferAppImage(flag: boolean): boolean {
  if (flag) {
    if (HOST !== "linux-x64") fail("unsupported", "--appimage is supported on Linux x64 only");
    return true;
  }
  const existing = installedUi();
  return existing?.kind === "hexu-appimage" || existing?.kind === "standalone-appimage";
}

function cleanAppImageEnv(): Record<string, string | undefined> {
  const env: Record<string, string | undefined> = { ...process.env };
  delete env.APPIMAGE;
  delete env.APPDIR;
  delete env.ARGV0;
  delete env.OWD;
  delete env.DISPLAY;
  delete env.WAYLAND_DISPLAY;
  delete env.WAYLAND_SOCKET;
  return env;
}

// Release requests must release both timers and keep-alive sockets on the native runtime.
const RELEASE_HEADERS = { "user-agent": "hexu", connection: "close" };

function requestDeadline(ms: number) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), ms);
  return { signal: controller.signal, clear: () => clearTimeout(timer) };
}

/** Fetches a page or file. The signal ends it if the server does not answer in time. */
async function get(url: string, redirect: "follow" | "manual", signal: AbortSignal): Promise<Response> {
  let response: Response;
  try {
    response = await fetch(url, { headers: RELEASE_HEADERS, redirect, signal });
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
async function latestTag(timeout: number): Promise<string> {
  const url = `${RELEASES}/latest`;
  const deadline = requestDeadline(timeout);
  try {
    const response = await get(url, "manual", deadline.signal);
    const tag = /\/releases\/tag\/([\w.-]+)$/.exec(response.headers.get("location") ?? "")?.[1];
    if (tag === undefined) fail("not_found", `${url}: no release found (HTTP ${response.status})`);
    return tag;
  } finally {
    deadline.clear();
  }
}

/** Best-effort fetch of recent releases from GitHub's API; returns undefined on error or rate limit. */
async function tryFetchReleasesList(timeout: number): Promise<GitHubRelease[] | undefined> {
  const url = `${API_BASE}/repos/${REPO}/releases?per_page=100`;
  const deadline = requestDeadline(timeout);
  try {
    const response = await fetch(url, {
      headers: { ...RELEASE_HEADERS, accept: "application/vnd.github+json" },
      signal: deadline.signal,
    });
    if (!response.ok) return undefined;
    const parsed = JSON.parse(await response.text());
    return Array.isArray(parsed) ? (parsed as GitHubRelease[]) : undefined;
  } catch {
    return undefined;
  } finally {
    deadline.clear();
  }
}

async function resolveLatestTags(opts: {
  checking?: boolean;
  needDaemon: boolean;
  needHexu?: boolean;
  uiAsset?: string;
}): Promise<{ tag: string; hexuTag?: string; uiTag: string }> {
  const timeout = opts.checking ? CHECK_REQUEST_MS : STALL_MS;
  const [releases, latestResult] = await Promise.all([
    opts.needHexu || opts.needDaemon || opts.uiAsset ? tryFetchReleasesList(timeout) : undefined,
    opts.needDaemon
      ? latestTag(timeout).then(
          (value) => ({ ok: true as const, value }),
          (error: unknown) => ({ ok: false as const, error }),
        )
      : undefined,
  ]);
  const latest = latestResult?.ok ? latestResult.value : undefined;
  const latestError = latestResult && !latestResult.ok ? latestResult.error : undefined;
  const hexuOnly = opts.needHexu && !opts.needDaemon;
  if (opts.needHexu && releases === undefined) {
    if (hexuOnly) fail("unavailable", "could not check hexu releases");
    warn("could not check hexu releases, skipping CLI self-update");
  }
  const resolved = resolveReleaseTags({
    releases,
    fallbackLatest: latest ?? (!hexuOnly && !opts.needDaemon && releases === undefined ? await latestTag(timeout) : undefined),
    hexuAsset: opts.needHexu ? HEXU_FILE : undefined,
    uiAsset: opts.uiAsset,
    daemonAssets: [PASEO_FILE],
  });
  const tag = hexuOnly ? resolved.hexuTag : opts.needDaemon ? resolved.daemonTag : resolved.uiTag;
  if (tag === undefined) {
    if (opts.needDaemon && latestError !== undefined) throw latestError;
    if (opts.needDaemon && releases === undefined && latest !== undefined && !isDaemonTag(latest)) {
      fail(
        "unavailable",
        `could not check daemon releases (/releases/latest points to ${latest})`,
        "check the network or GitHub API limit and try again",
      );
    }
    fail("not_found", `no release found for ${hexuOnly ? HEXU_FILE : HOST}`);
  }
  return { tag, hexuTag: resolved.hexuTag, uiTag: resolved.uiTag ?? tag };
}

function sha256(bytes: Uint8Array): string {
  return createHash("sha256").update(bytes).digest("hex");
}

async function fetchSha256(tag: string, name: string, timeout = STALL_MS): Promise<string> {
  const url = `${RELEASES}/download/${tag}/${name}.sha256`;
  const deadline = requestDeadline(timeout);
  const signal = deadline.signal;
  try {
    const response = await get(url, "follow", signal);
    const digest = (await response.text()).split(/\s/)[0];
    if (!/^[a-fA-F0-9]{64}$/.test(digest)) fail("checksum", `invalid checksum for ${name}`);
    return digest.toLowerCase();
  } catch (error) {
    if (signal.aborted) fail("timeout", `${url}: checksum request timed out`, "try again");
    if (error instanceof TypeError) fail("unavailable", `${url}: the connection broke`, "try again");
    throw error;
  } finally {
    deadline.clear();
  }
}

/** Downloads a release file and verifies its adjacent `<name>.sha256`. */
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
  return readTag(join(OPT, current, ".hexu-tag")) ?? readTag(join(OPT, "release"));
}

const PASEO_BIN = `hexud${EXE}`;
const LEGACY_BIN = `paseo${EXE}`;
const PASEO_LINK = join(BIN, IS_WIN ? "hexud.cmd" : "hexud");
/** A second name for the same program. Left alone if another Paseo has it. */
const ALIAS_LINK = join(BIN, IS_WIN ? "paseo.cmd" : "paseo");
const WIN_SHIM_MARKER = "REM hexu";

const UI_LINK = join(BIN, IS_WIN ? "hexu-ui.cmd" : "hexu-ui");
const UI_ENTRY = join(PREFIX, "share", "applications", "hexu.desktop");
const UI_MARKER = "X-hexu-Managed=true";

/** Finds the desktop entry template in a release directory. */
function releaseDesktopFile(dir: string): string | undefined {
  const file = join(dir, "hexu.desktop");
  return existsSync(file) ? file : undefined;
}

function isManagedDesktopEntry(path: string): boolean {
  return existsSync(path) && readFileSync(path, "utf8").includes(UI_MARKER);
}

/** The hexu-ui executable inside `dir` (`hexu-ui.AppImage`, `hexu-ui`, or `hexu-ui.exe`). */
function releaseUiBinary(dir: string): string | undefined {
  const names = IS_WIN ? ["hexu-ui.exe"] : ["hexu-ui.AppImage", "hexu-ui"];
  for (const name of names) {
    const file = join(dir, name);
    if (existsSync(file)) return file;
  }
  return undefined;
}

/** The active hexu-managed hexu-ui binary (in `current`, or standalone under `opt/hexu/hexu-ui`). */
function managedUiBinary(): { target: string; dir: string } | undefined {
  const current = currentRelease();
  if (current !== undefined) {
    const dir = join(OPT, IS_WIN ? current : "current");
    const file = releaseUiBinary(dir);
    if (file !== undefined) return { target: file, dir };
  }
  const standaloneDir = join(OPT, "hexu-ui");
  const standalone = releaseUiBinary(standaloneDir);
  if (standalone !== undefined) return { target: standalone, dir: standaloneDir };
  return undefined;
}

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

/** Returns undefined for a missing launcher and an empty string for one hexu does not own. */
function launcherTarget(link: string): string | undefined {
  const target = readLink(link);
  if (target === undefined) return undefined;
  if (!IS_WIN) {
    return [PASEO_BIN, LEGACY_BIN].some((name) => target === join(OPT, "current", name)) ? target : "";
  }
  if (target !== "" || !lstatSync(link).isFile()) return "";
  const text = readFileSync(link, "utf8");
  const path = /^@echo off\r\nREM hexu\r\n"([^"]+)" %\*\r\n$/.exec(text)?.[1];
  if (!path || dirname(dirname(path)) !== OPT) return "";
  return [PASEO_BIN, LEGACY_BIN].includes(basename(path)) ? path : "";
}

function checkPaseoLink(): void {
  if (launcherTarget(PASEO_LINK) === "") {
    fail("conflict", `${PASEO_LINK} exists and is not a hexu link`, "move it away first");
  }
}

function linkPaseo(opts?: { skipNewAlias?: boolean }): boolean {
  const binary = neededPaseo();
  let changed = false;
  for (const link of [PASEO_LINK, ALIAS_LINK]) {
    const target = launcherTarget(link);
    if (target === binary) continue;
    if (target === "") {
      warn(`left ${link}, not a hexu link; the installed Paseo is ${PASEO_LINK}`);
      continue;
    }
    if (link === ALIAS_LINK && target === undefined && opts?.skipNewAlias) {
      continue;
    }
    mkdirSync(BIN, { recursive: true });
    if (IS_WIN) replaceFile(link, `@echo off\r\n${WIN_SHIM_MARKER}\r\n"${binary}" %*\r\n`);
    else replaceLink(binary, link);
    changed = true;
  }
  return changed;
}

/** Links hexu-ui and adds it to the desktop's menu, if the release has it. Returns whether that changed anything. */
function linkUi(): boolean {
  const found = managedUiBinary();
  if (found === undefined) return removeUi();
  const { target, dir } = found;
  if (IS_WIN) {
    const current = windowsUiShimTarget(UI_LINK, OPT);
    if (current === "") {
      warn(`left ${UI_LINK}, not a hexu link; the installed one is ${target}`);
      return false;
    }
    if (current !== target) {
      mkdirSync(BIN, { recursive: true });
      replaceFile(UI_LINK, windowsShimText(target));
    }
    const systemRoot = process.env.SystemRoot;
    if (systemRoot) {
      const shell = join(systemRoot, "System32", "WindowsPowerShell", "v1.0", "powershell.exe");
      const result = spawnSync(shell, ["-NoProfile", "-NonInteractive", "-Command", registerWindows], {
        env: { ...process.env, HEXU_UI_APP: target },
        encoding: "utf8",
        windowsHide: true,
      });
      if (result.status !== 0) warn("Could not register hexu URLs");
    }
    return current !== target;
  }
  const link = readLink(UI_LINK);
  if (link !== undefined && !link.startsWith(OPT + "/")) {
    warn(`left ${UI_LINK}, not a hexu link; the installed one is ${target}`);
    return false;
  }
  const desktopFile = releaseDesktopFile(dir);
  const entry = desktopFile !== undefined
    ? readFileSync(desktopFile, "utf8")
        .replace(/^Exec=.*$/m, () => `Exec="${UI_LINK.replace(/["\\`$]/g, "\\$&").replace(/%/g, "%%").replace(/\\/g, "\\\\")}" %u`)
        .replace(/^Icon=.*$/m, () => `Icon=${join(dir, "hexu.png")}`)
        .replace(/\n*$/, `\n${UI_MARKER}\n`)
    : undefined;
  const old = existsSync(UI_ENTRY) ? readFileSync(UI_ENTRY, "utf8") : undefined;
  const canWriteEntry = entry !== undefined && (old === undefined || old.includes(UI_MARKER));
  const desktopChanged = canWriteEntry && old !== entry;
  if (link !== target) {
    mkdirSync(BIN, { recursive: true });
    replaceLink(target, UI_LINK);
  }
  if (desktopChanged) {
    mkdirSync(dirname(UI_ENTRY), { recursive: true });
    replaceFile(UI_ENTRY, entry);
  }
  if (HOST.startsWith("linux-") && canWriteEntry && entry.includes("x-scheme-handler/hexu;")) {
    spawnSync("/bin/sh", ["-c", registerLinux, "hexu-ui-register", dirname(UI_ENTRY)], { stdio: "ignore" });
  }
  return link !== target || desktopChanged;
}

/** Removes what linkUi made. Returns whether there was anything. */
function removeUi(): boolean {
  if (IS_WIN) {
    const target = windowsUiShimTarget(UI_LINK, OPT);
    if (target) {
      rmSync(UI_LINK);
      return true;
    }
    if (target === "") warn(`left ${UI_LINK}, not a hexu link`);
    return false;
  }
  const linked = readLink(UI_LINK)?.startsWith(OPT + "/") === true;
  if (linked) rmSync(UI_LINK);
  const listed = isManagedDesktopEntry(UI_ENTRY);
  if (listed) rmSync(UI_ENTRY);
  return linked || listed;
}

/** Preserves an existing hexu-managed UI binary inside `files` when updating only the daemon. */
function carryOverInstalledUi(files: string): boolean {
  const current = currentRelease();
  if (current === undefined) return false;
  const prevDir = join(OPT, current);
  const existing = releaseUiBinary(prevDir);
  if (existing === undefined) return false;
  const name = basename(existing);
  copyFileSync(existing, join(files, name));
  if (!IS_WIN) chmodSync(join(files, name), 0o755);
  for (const extra of [".hexu-ui-tag", "hexu.desktop", "hexu.png"]) {
    const src = join(prevDir, extra);
    if (existsSync(src)) copyFileSync(src, join(files, extra));
  }
  return true;
}

/** Makes a release from the files that `put` writes into the folder it is given, and makes it current. */
async function unpack(
  tag: string,
  uiSpec: UiAssetSpec | undefined,
  put: (folder: string) => Promise<void>,
  opts?: { uiTag?: string; preserveExistingUi?: boolean; skipNewAlias?: boolean },
): Promise<boolean> {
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
  let uiInstalled = false;
  if (uiSpec !== undefined && !uiSpec.isMacDmg && existsSync(join(stage, uiSpec.asset))) {
    uiInstalled = unpackUi(join(stage, uiSpec.asset), files, uiSpec);
  } else if (opts?.preserveExistingUi) {
    carryOverInstalledUi(files);
  }
  const { version } = JSON.parse(readFileSync(join(files, "package.json"), "utf8")) as { version: string };
  if (!/^[\w.-]+$/.test(version)) fail("parse", `${PASEO_FILE} has no usable version`);
  await fetchTranscribe(files);
  // Running daemons can still load files from their original release directory.
  const name = `paseo-${version}-porffor-${HOST}`;
  let release = name;
  for (let revision = 2; existsSync(join(OPT, release)); revision++) release = `${name}-${revision}`;
  writeFileSync(join(files, ".hexu-tag"), `${tag}\n`);
  if (uiInstalled) writeFileSync(join(files, ".hexu-ui-tag"), `${opts?.uiTag ?? tag}\n`);
  flushTree(files);
  renameSync(files, join(OPT, release));
  rmSync(stage, { recursive: true, force: true });
  activateRelease(release, opts);
  return uiInstalled;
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
    warn(`${(error as Error).message}. GGUF speech models will not work until "hexu install" fetches transcribe.cpp`);
    rmSync(partial, { recursive: true, force: true });
  } finally {
    rmSync(archive, { force: true });
  }
}

/** Runs a downloaded Linux hexu-ui binary or AppImage with clean AppImage env vars. */
function runLinuxUiHelper(target: string, args: string[], isAppImage: boolean): boolean {
  const env = cleanAppImageEnv();
  if (spawnSync(target, args, { stdio: "ignore", env }).status === 0) return true;
  if (isAppImage) {
    return spawnSync(target, args, { stdio: "ignore", env: { ...env, APPIMAGE_EXTRACT_AND_RUN: "1" } }).status === 0;
  }
  return false;
}

/** Puts hexu-ui, its menu entry, icon and licenses among the files. Paseo works without them. */
function unpackUi(file: string, files: string, spec: UiAssetSpec): boolean {
  const target = join(files, spec.storedName);
  renameSync(file, target);
  if (spec.isWindowsExe) {
    if (spawnSync(target, ["--version"], { stdio: "ignore" }).status === 0) return true;
    rmSync(target, { force: true });
    warn("left out hexu-ui.exe, which did not start here");
    return false;
  }
  chmodSync(target, 0o755);
  if (runLinuxUiHelper(target, ["desktop-files", files], spec.isAppImage)) return true;
  rmSync(target, { force: true });
  warn("left out hexu-ui, which does not run here: it needs glibc 2.28 or newer");
  return false;
}

function activateRelease(release: string, opts?: { skipNewAlias?: boolean }): void {
  checkPaseoLink();
  const previous = currentRelease();
  const previousTag = installedTag();
  if (previous && previousTag && !existsSync(join(OPT, previous, ".hexu-tag"))) {
    replaceFile(join(OPT, previous, ".hexu-tag"), `${previousTag}\n`);
  }
  // Persist previous BEFORE flipping current so a crash right after the flip
  // still leaves `hexu rollback` knowing the prior release.
  if (previous && previous !== release) replaceFile(join(OPT, "previous"), `${previous}\n`);
  if (IS_WIN) replaceFile(join(OPT, "current"), `${release}\n`);
  else replaceLink(release, join(OPT, "current"));
  const tag = readTag(join(OPT, release, ".hexu-tag"));
  const record = join(OPT, "release");
  if (tag === undefined) rmSync(record, { force: true });
  else replaceFile(record, `${tag}\n`);
  linkPaseo(opts);
  linkUi();
}

function acquireInstallLock(): LockHandle {
  return acquireLockFile(join(PREFIX, "opt", ".hexu.lock"), { label: OPT });
}

function lockedSync<T>(change: () => T): T {
  const lock = acquireInstallLock();
  try {
    return change();
  } finally {
    lock.release();
  }
}

/** Serializes installation changes across hexu processes. */
async function locked<T>(change: () => Promise<T>): Promise<T> {
  const lock = acquireInstallLock();
  try {
    return await change();
  } finally {
    lock.release();
  }
}

/** A missing optional asset is distinct from a failed check. */
async function tryFetchSha256(tag: string, name: string, timeout = STALL_MS): Promise<string | undefined> {
  try {
    return await fetchSha256(tag, name, timeout);
  } catch (error) {
    if (error instanceof HexuError && error.kind === "not_found") return undefined;
    throw error;
  }
}

/** Installs or updates `hexu.app` from `hexu-ui-macos.dmg` on macOS without modifying the signed bundle. */
async function updateMacUi(tag: string, required: boolean): Promise<boolean> {
  const existing = installedUi();
  if (!required && existing?.kind !== "macos-app") {
    note("install the macOS desktop client with: hexu update --only hexu-ui");
    return false;
  }
  const expected = required ? await fetchSha256(tag, "hexu-ui-macos.dmg") : await tryFetchSha256(tag, "hexu-ui-macos.dmg");
  if (expected === undefined) {
    warn(`hexu-ui-macos.dmg is not published for ${tag} yet`);
    return false;
  }
  const target = macAppTarget(HOME_DIR, existing);
  const targetDir = dirname(target);
  // Recover an interrupted macOS .app swap if a previous run was killed after moving target aside.
  if (!existsSync(target) && existsSync(targetDir)) {
    const oldPrefix = `.${basename(target)}.`;
    const leftovers = readdirSync(targetDir)
      .filter((name) => name.startsWith(oldPrefix) && name.endsWith(".old"))
      .sort();
    if (leftovers.length > 0) {
      const recovery = join(targetDir, leftovers[leftovers.length - 1]!);
      try {
        renameSync(recovery, target);
        flushDir(targetDir);
      } catch {
        // Proceed with fresh install if backup recovery fails.
      }
    }
  }
  if (existing?.kind === "macos-app" && existing.sha256 === expected && existsSync(target)) {
    return false;
  }
  const stage = join(OPT, `.hexu-ui-macos-stage.${process.pid}`);
  const disk = join(stage, "disk");
  const dmg = join(stage, "hexu-ui-macos.dmg");
  const staged = join(targetDir, `.${basename(target)}.${process.pid}.new`);
  rmSync(stage, { recursive: true, force: true });
  mkdirSync(disk, { recursive: true });
  mkdirSync(targetDir, { recursive: true });
  rmSync(staged, { recursive: true, force: true });
  let mounted = false;
  try {
    writeFileSync(dmg, await download(tag, "hexu-ui-macos.dmg", expected));
    const attach = spawnSync(
      "hdiutil",
      ["attach", "-quiet", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint", disk, dmg],
      { stdio: ["ignore", "ignore", "inherit"] },
    );
    if (attach.status !== 0) fail("io", "hdiutil could not mount hexu-ui-macos.dmg");
    mounted = true;
    const sourceBundle = join(disk, MAC_APP_NAME);
    if (!existsSync(sourceBundle)) fail("io", `hexu-ui-macos.dmg does not contain ${MAC_APP_NAME}`);
    const ditto = spawnSync("ditto", [sourceBundle, staged], { stdio: ["ignore", "ignore", "inherit"] });
    if (ditto.status !== 0) fail("io", `ditto could not copy ${MAC_APP_NAME}`);
    spawnSync("hdiutil", ["detach", "-quiet", "-force", disk], { stdio: "ignore" });
    mounted = false;
    flushTree(staged);
    const probe = spawnSync(join(staged, "Contents", "MacOS", MAC_APP_EXECUTABLE), ["--version"], { stdio: "ignore" });
    if (probe.status !== 0) fail("io", `downloaded ${MAC_APP_NAME} did not start`);
    const backup = join(targetDir, `.${basename(target)}.${process.pid}.old`);
    rmSync(backup, { recursive: true, force: true });
    if (existsSync(target)) renameSync(target, backup);
    try {
      renameSync(staged, target);
      flushDir(targetDir);
    } catch (error) {
      if (existsSync(backup) && !existsSync(target)) {
        try {
          renameSync(backup, target);
          flushDir(targetDir);
        } catch {
          // Keep the original error.
        }
      }
      throw error;
    }
    rmSync(backup, { recursive: true, force: true });
    mkdirSync(OPT, { recursive: true });
    replaceFile(join(OPT, "hexu-ui-macos.json"), JSON.stringify({ tag, sha256: expected, path: target }) + "\n");
    return true;
  } finally {
    if (mounted) spawnSync("hdiutil", ["detach", "-quiet", "-force", disk], { stdio: "ignore" });
    rmSync(staged, { recursive: true, force: true });
    rmSync(stage, { recursive: true, force: true });
  }
}

/** Updates only hexu-ui (hexu-managed binary/AppImage/Windows exe, standalone AppImage, or macOS hexu.app). */
async function updateUiOnly(tag: string, appImageFlag: boolean): Promise<boolean> {
  const useAppImage = preferAppImage(appImageFlag);
  const spec = resolveUiSpec(useAppImage);
  if (spec === undefined) fail("unsupported", `no hexu-ui release is published for ${HOST}`);
  if (spec.isMacDmg) return updateMacUi(tag, true);

  const existing = installedUi();
  const expected = await fetchSha256(tag, spec.asset);

  // Standalone AppImage outside opt/hexu: update in place atomically.
  if (existing?.kind === "standalone-appimage" && !appImageFlag) {
    if (existing.sha256 === expected) return false;
    const bytes = await download(tag, spec.asset, expected);
    const staged = join(dirname(existing.path), `.${basename(existing.path)}.${process.pid}.new`);
    try {
      writeFileSync(staged, bytes);
      chmodSync(staged, 0o755);
      if (!runLinuxUiHelper(staged, ["--version"], true)) {
        fail("io", `downloaded ${spec.asset} did not start`);
      }
      replaceExecutable(existing.path, staged);
    } finally {
      rmSync(staged, { force: true });
    }
    return true;
  }

  // Managed inside the active release folder, or standalone under opt/hexu/hexu-ui.
  const current = currentRelease();
  const targetDir = current !== undefined ? join(OPT, current) : join(OPT, "hexu-ui");
  mkdirSync(targetDir, { recursive: true });
  const target = join(targetDir, spec.storedName);
  if (existsSync(target) && sha256File(target) === expected) {
    linkUi();
    return false;
  }

  const bytes = await download(tag, spec.asset, expected);
  const staged = join(targetDir, `.${spec.storedName}.${process.pid}.new`);
  try {
    writeFileSync(staged, bytes);
    if (spec.isWindowsExe) {
      if (spawnSync(staged, ["--version"], { stdio: "ignore" }).status !== 0) {
        fail("io", `downloaded ${spec.asset} did not start`);
      }
    } else {
      chmodSync(staged, 0o755);
      if (!runLinuxUiHelper(staged, ["--version"], spec.isAppImage)) {
        fail("io", `downloaded ${spec.asset} did not start (needs glibc 2.28 or newer)`);
      }
    }
    replaceExecutable(target, staged);
    if (!spec.isWindowsExe) {
      runLinuxUiHelper(target, ["desktop-files", targetDir], spec.isAppImage);
    }
  } finally {
    rmSync(staged, { force: true });
  }
  replaceFile(join(targetDir, ".hexu-ui-tag"), `${tag}\n`);
  // Relink bin/hexu-ui BEFORE removing the old flavor so bin/hexu-ui never dangles.
  linkUi();
  if (!IS_WIN) {
    const other = join(targetDir, spec.isAppImage ? "hexu-ui" : "hexu-ui.AppImage");
    if (existsSync(other)) rmSync(other, { force: true });
  }
  return true;
}

/** Installs a release (with optional independent `uiTag`). Returns `{ paseoChanged, hexuUiChanged }`. */
async function install(
  tag: string,
  opts?: { appImage?: boolean; includeUi?: boolean; uiTag?: string; skipNewAlias?: boolean },
): Promise<{ paseoChanged: boolean; hexuUiChanged: boolean }> {
  checkPaseoLink();
  const includeUi = opts?.includeUi ?? true;
  const effectiveUiTag = opts?.uiTag ?? tag;
  const useAppImage = includeUi && preferAppImage(opts?.appImage === true);
  const uiSpec = includeUi ? resolveUiSpec(useAppImage) : undefined;
  const current = currentRelease();

  if (installedTag() === tag && installedPaseo() !== undefined && current !== undefined) {
    await fetchTranscribe(join(OPT, current));
    const linkedPaseo = linkPaseo({ skipNewAlias: opts?.skipNewAlias });
    let hexuUiChanged = false;
    if (includeUi && uiSpec !== undefined) {
      if (uiSpec.isMacDmg) {
        hexuUiChanged = await updateMacUi(effectiveUiTag, false);
      } else if (opts?.appImage === true && !existsSync(join(OPT, current, uiSpec.storedName))) {
        hexuUiChanged = await updateUiOnly(effectiveUiTag, true);
      } else {
        const existing = installedUi();
        if (existing?.kind === "standalone-appimage") {
          hexuUiChanged = await updateUiOnly(effectiveUiTag, false);
        } else if (
          existing !== undefined &&
          existing.tag !== effectiveUiTag &&
          !(existing.tag !== undefined && isNewerTag(existing.tag, effectiveUiTag))
        ) {
          hexuUiChanged = await updateUiOnly(effectiveUiTag, false);
        }
      }
    }
    const linkedUi = linkUi();
    return { paseoChanged: linkedPaseo, hexuUiChanged: hexuUiChanged || linkedUi };
  }

  let uiInstalled = false;
  await unpack(
    tag,
    uiSpec,
    async (folder) => {
      writeFileSync(join(folder, PASEO_FILE), await download(tag, PASEO_FILE));
      if (uiSpec !== undefined && !uiSpec.isMacDmg) {
        if (uiSpec.isWindowsExe) {
          const sum = await tryFetchSha256(effectiveUiTag, uiSpec.asset);
          if (sum === undefined) {
            warn(`${uiSpec.asset} is not published for ${effectiveUiTag}; installed hexud without hexu-ui`);
          } else {
            writeFileSync(join(folder, uiSpec.asset), await download(effectiveUiTag, uiSpec.asset, sum));
            uiInstalled = true;
          }
        } else {
          writeFileSync(join(folder, uiSpec.asset), await download(effectiveUiTag, uiSpec.asset));
          uiInstalled = true;
        }
      }
    },
    { uiTag: effectiveUiTag, preserveExistingUi: !includeUi, skipNewAlias: opts?.skipNewAlias },
  );
  let macChanged = false;
  if (includeUi && uiSpec?.isMacDmg) {
    macChanged = await updateMacUi(effectiveUiTag, false);
  }
  return { paseoChanged: true, hexuUiChanged: uiInstalled || macChanged };
}

/** Installs the files of `make dist`: a hexud, and the hexu-ui beside it if there is one. Returns their tag. */
async function installLocal(file: string, appImageFlag: boolean, opts?: { skipNewAlias?: boolean }): Promise<string> {
  const uiSpec = resolveUiSpec(appImageFlag);
  const ui = uiSpec === undefined || uiSpec.isMacDmg ? undefined : join(dirname(file), uiSpec.asset);
  const files = ui !== undefined && existsSync(ui) ? [file, ui] : [file];
  for (const path of files) {
    for (const needed of [path, `${path}.sha256`]) if (!existsSync(needed)) fail("not_found", `${needed} does not exist`);
    const sum = readFileSync(`${path}.sha256`, "utf8").split(/\s/)[0];
    if (sha256(readFileSync(path)) !== sum) fail("checksum", `checksum mismatch for ${path}`, "build it again: make dist");
  }
  const tag = `local:${basename(file)}`;
  await unpack(
    tag,
    uiSpec,
    async (folder) => {
      copyFileSync(file, join(folder, PASEO_FILE));
      if (files.length > 1 && uiSpec !== undefined) copyFileSync(files[1], join(folder, uiSpec.asset));
    },
    opts,
  );
  return tag;
}

async function updateHexu(tag: string): Promise<boolean> {
  if (!newerHexuRelease(tag, VERSION)) return false;
  if (/^(bun|node)(\.exe)?$/.test(basename(SELF))) fail("unsupported", "self-update requires a compiled hexu");
  const expected = await fetchSha256(tag, HEXU_FILE);
  if (expected === sha256File(SELF)) return false;
  replaceHexu(SELF, await download(tag, HEXU_FILE, expected), expected, tag);
  return true;
}

/** Deletes the installation. Returns false if absent. */
function remove(): boolean {
  const installed = existsSync(OPT);
  for (const link of [PASEO_LINK, ALIAS_LINK]) {
    const target = launcherTarget(link);
    if (target) rmSync(link);
    else if (target === "") warn(`left ${link}, not a hexu link`);
  }
  removeUi();
  rmSync(OPT, { recursive: true, force: true });
  return installed;
}

/** The installed Paseo, which need not be the one on PATH. */
function installedPaseo(): string | undefined {
  return releaseBinary(join(OPT, IS_WIN ? (currentRelease() ?? "") : "current"));
}

function neededPaseo(): string {
  return installedPaseo() ?? fail("not_found", "Paseo is not installed", "run: hexu install");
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
    const tag = (active ? installedTag() : readTag(join(path, ".hexu-tag"))) ?? null;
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

function unmanagedDaemonExecutable(home: string): string | null {
  const lock = readLocalDaemonPidInfo(home);
  return lock ? processExecutable(lock.pid) : null;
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
    const managedUi = managedUiBinary();
    if (managedUi !== undefined && !existsSync(UI_LINK)) {
      issues.push(`desktop launcher missing or broken: ${UI_LINK}`);
    }
    if (!IS_WIN && managedUi !== undefined && releaseDesktopFile(managedUi.dir) !== undefined && !existsSync(UI_ENTRY)) {
      issues.push(`desktop menu entry missing: ${UI_ENTRY}`);
    }
  }
  const daemon = observed?.daemon ?? null;
  const pid = daemon?.pid ?? null;
  const endpoint = daemon?.listen ?? config.endpoint;
  const executable = pid === null ? null : processExecutable(pid);
  const workerPid = observed?.worker ?? null;
  const worker_executable = workerPid === null ? null : processExecutable(workerPid);
  const optReal = existsSync(OPT) ? realpathSync(OPT) : null;
  const runningRelease = executable && optReal ? executableRelease(executable, optReal) : undefined;
  const workerRelease = worker_executable && optReal ? executableRelease(worker_executable, optReal) : undefined;
  const activeRelease = currentRelease();
  if (observed?.desktop || (executable && runningRelease === undefined)) {
    issues.push(installationMismatch(PREFIX, executable, observed?.desktop === true));
  } else if (workerRelease && workerRelease !== activeRelease) {
    issues.push(`daemon worker is running ${workerRelease}; run hexu restart to switch releases (or hexu reload for worker hot-reload)`);
  } else if (runningRelease && runningRelease !== activeRelease && workerRelease === undefined) {
    issues.push(`daemon is running ${runningRelease}; run hexu restart to switch releases`);
  }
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
    issues.push("workspace-sandbox is set to cgroup, but the running daemon has no delegated workspaces cgroup; run hexu restart");
  }
  const tag = binary === undefined ? null : installedTag() ?? null;
  if (binary) issues.push(...outdatedSkills(dirname(binary), homedir(), process.env.CODEX_HOME, process.env.XDG_CONFIG_HOME));
  const computerUse = computerUsePrerequisites();
  result({ prefix: PREFIX, tag, home, endpoint, configured_endpoint: config.endpoint, daemon, executable, worker_executable, listener, issues, computer_use: computerUse }, [
    `prefix: ${PREFIX}`, `release: ${tag ?? currentRelease() ?? "none"}`, `home: ${home}`,
    `configured endpoint: ${config.endpoint}`, `target endpoint: ${endpoint}`,
    `listener ownership: ${listener}`, `daemon executable: ${executable ?? "unknown"}`,
    ...(worker_executable ? [`worker executable: ${worker_executable}`] : []),
    ...(daemon ? [daemonText(daemon)] : []), ...standardPaseoWarning(binary === undefined ? unmanagedDaemonExecutable(home) : executable),
    ...issues, ...computerUseText(computerUse),
  ].join("\n"));
}

async function status(directory: string, home: string[]): Promise<void> {
  const binary = installedPaseo();
  const tag = binary === undefined ? null : (installedTag() ?? null);
  const path = binary === undefined ? null : join(OPT, currentRelease() ?? "current");
  const version = readReleaseVersion(path);
  const config = daemonConfig(directory);
  const observed = binary === undefined ? null : observeDaemon(binary, home);
  const daemon =
    observed === null
      ? null
      : await buildDaemonStatusDetail(observed.daemon, observed.reply, { releaseVersion: version });
  const target = launcherTarget(PASEO_LINK) || null;
  const ui = installedUi();
  const hexu_ui = ui?.path ?? null;
  const uiDisplay = hexu_ui !== null && !IS_WIN && readLink(UI_LINK) === hexu_ui ? UI_LINK : hexu_ui;
  const service = detectServiceStatus();
  const statusReport: StatusReport = {
    hexu_version: VERSION,
    tag,
    version,
    path,
    link: PASEO_LINK,
    link_target: target,
    hexu_ui,
    hexu_ui_tag: ui?.tag ?? null,
    home: directory,
    configured_endpoint: config.endpoint,
    service,
    daemon,
  };
  const unmanagedExecutable = binary === undefined ? unmanagedDaemonExecutable(directory) : null;
  const link = homeLink();
  const shared = isLink(link) && linkedHome() === directory ? link : null;
  result(statusReport, formatStatusText(statusReport, { prefix: PREFIX, uiDisplay, unmanagedExecutable, homeLink: shared }));
  if (binary === undefined) note("install it with: hexu install");
  else if (!daemon?.running) note("start the daemon with: hexu start");
}

function daemonSetting(name: DaemonSettingName, config: ReturnType<typeof daemonConfig>) {
  const { useUgit, worktreesRoot, workspaceSandbox, configError } = config;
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
  const run = spawnSync(installedPaseo() ?? "hexud", ["daemon", "config", ...args, ...home, "--json"],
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
  let reply;
  try {
    reply = JSON.parse(run.stdout);
  } catch {
    fail("daemon", "hexud daemon config did not answer with JSON", "verify the saved value with hexu config get " + name);
  }
  if (reply?.applied === false && typeof reply.message === "string") note(reply.message);
  if (name === "worktrees-root") note("restart the daemon to use the new worktree directory");
}

function reportPluginSyncNotes(paseoHome: string, sync: SyncBundledPluginsResult): void {
  for (const warning of sync.warnings) warn(warning);
  const parts: string[] = [];
  if (sync.seeded.length > 0) {
    parts.push(`seeded ${sync.seeded.length} bundled plugin${sync.seeded.length === 1 ? "" : "s"}`);
  }
  if (sync.updated.length > 0) {
    parts.push(`updated ${sync.updated.length} bundled plugin${sync.updated.length === 1 ? "" : "s"}`);
  }
  if (parts.length > 0) note(`${parts.join(", ")} in ${join(paseoHome, "plugins")}`);
}

function reportUnmigratedHomeNotice(paseoHome: string): void {
  note(
    `existing Paseo installation detected in ${paseoHome}; left config.json and plugins untouched`,
  );
  note(
    `run "hexu migrate" when ready to migrate to the hexu daemon, or "hexu plugins sync" to seed bundled plugins explicitly`,
  );
}

function syncActiveReleasePlugins(paseoHome: string, tagOverride?: string): SyncBundledPluginsResult | undefined {
  const current = currentRelease();
  if (current === undefined) return undefined;
  if (isUnmigratedExistingPaseoHome(paseoHome)) {
    reportUnmigratedHomeNotice(paseoHome);
    return undefined;
  }
  const releaseDir = join(OPT, current);
  const tag = tagOverride ?? installedTag() ?? current;
  const sync = syncBundledPlugins({ releaseDir, paseoHome, tag });
  reportPluginSyncNotes(paseoHome, sync);
  return sync;
}

/** Links `~/.hexu/paseo` to the Paseo home, unless the command or `PASEO_HOME` names one. */
function shareHome({ command, args }: Invocation): void {
  const starts = command === "install" || command === "start" || command === "restart";
  const fixes = command === "migrate" && (args.fix === "true" || args.apply === "true") && args["dry-run"] !== "true";
  if (!(starts || fixes) || args.home !== undefined || process.env.PASEO_HOME) return;
  try {
    if (linkHome()) note(`linked ${homeLink()} to ~/.paseo, shared with upstream Paseo`);
  } catch (error) {
    if (error instanceof HexuError) throw error;
    // `~/.paseo` is used without the link too.
    warn(`cannot create ${homeLink()}: ${error instanceof Error ? error.message : String(error)}`);
  }
}

async function run(invocation: Invocation): Promise<void> {
  const { command, args, words } = invocation;
  shareHome(invocation);
  const directory = daemonHome(args.home);
  const home = ["--home", directory];
  switch (command) {
    case "pair": {
      // Paseo reads the terminal width from stdout to decide whether the QR fits.
      const child = spawnSync(installedPaseo() ?? "hexud", pairArgs(args, outputFormat()), {
        stdio: "inherit",
        env: { ...process.env, PASEO_HOME: directory },
      });
      if ((child.error as NodeJS.ErrnoException | undefined)?.code === "ENOENT") fail("not_found", "Paseo is not installed", "run: hexu install");
      if (child.error) throw child.error;
      if (child.status !== 0) process.exit(child.status ?? 1);
      return;
    }
    case "install": {
      const { file } = args;
      const appImage = args.appimage === "true";
      if (appImage && HOST !== "linux-x64") fail("unsupported", "--appimage is supported on Linux x64 only");
      let tag: string;
      let hexuUiTag: string | null = null;
      if (file !== undefined) {
        tag = `local:${basename(file)}`;
      } else {
        const uiSpec = resolveUiSpec(preferAppImage(appImage));
        const resolved = await resolveLatestTags({
          needDaemon: true,
          uiAsset: uiSpec?.asset,
        });
        tag = resolved.tag;
        hexuUiTag = resolved.uiTag;
      }
      const preserveExistingHome = isUnmigratedExistingPaseoHome(directory);
      const changed = await locked(async () => {
        let installedChanged: boolean;
        if (file !== undefined) {
          installedChanged = (await installLocal(file, appImage, { skipNewAlias: preserveExistingHome })) === tag;
        } else {
          const { paseoChanged, hexuUiChanged } = await install(tag, {
            appImage,
            uiTag: hexuUiTag ?? tag,
            skipNewAlias: preserveExistingHome,
          });
          installedChanged = paseoChanged || hexuUiChanged;
        }
        const pluginsSync = syncActiveReleasePlugins(directory, tag);
        return installedChanged || pluginsSync?.changed === true;
      });
      const path = join(OPT, currentRelease() ?? "current");
      const versionLabel = hexuUiTag !== null && hexuUiTag !== tag ? `${tag} (hexu-ui ${hexuUiTag})` : tag;
      result(
        { tag, hexu_ui_tag: hexuUiTag, path, changed },
        changed ? `installed Paseo ${versionLabel} in ${path}` : `Paseo ${versionLabel} is installed already`,
      );
      if (changed && managedUiBinary() !== undefined) note("open the desktop client: hexu-ui");
      if (changed && !preserveExistingHome) note("start the daemon with hexu start, or switch a running daemon with hexu restart");
      return;
    }
    case "update": {
      const only = normalizeUpdateTarget(args.only);
      const appImage = args.appimage === "true";
      if (appImage && HOST !== "linux-x64") fail("unsupported", "--appimage is supported on Linux x64 only");
      const needHexu = only === undefined || only === "hexu";
      const needDaemon = only === undefined || only === "hexud";
      const needUi = only === undefined || only === "hexu-ui";
      const uiSpec = needUi ? resolveUiSpec(preferAppImage(appImage)) : undefined;
      const { tag, hexuTag, uiTag } = await resolveLatestTags({ needDaemon, needHexu, uiAsset: uiSpec?.asset, checking: args.check === "true" });

      if (args.check === "true") {
        const checkHexu = hexuTag !== undefined && newerHexuRelease(hexuTag, VERSION);
        const selfSha = checkHexu ? sha256File(SELF) : undefined;
        const [remoteHexuSha, remoteUiSha] = await Promise.all([
          checkHexu ? fetchSha256(hexuTag, HEXU_FILE, CHECK_REQUEST_MS) : undefined,
          uiSpec ? tryFetchSha256(uiTag, uiSpec.asset, CHECK_REQUEST_MS) : undefined,
        ]);
        const checkReport = buildUpdateCheckReport({
          latestTag: tag,
          latestHexuTag: hexuTag,
          latestUiTag: uiTag,
          currentTag: needDaemon ? installedTag() : undefined,
          hexuVersion: VERSION,
          hasPaseo: needDaemon && installedPaseo() !== undefined,
          selfSha256: selfSha,
          remoteHexuSha256: remoteHexuSha,
          installedUi: needUi ? installedUi() : undefined,
          remoteUiSha256: remoteUiSha,
          uiSupported: uiSpec !== undefined,
          only,
        });
        result(checkReport, formatUpdateCheckText(checkReport));
        if (checkReport.update_available) note("install available updates with: hexu update");
        return;
      }

      if (needDaemon) checkPaseoLink();
      // Continue a full update under the new CLI after releasing the installation lock.
      let hexuChanged = needHexu && process.env.HEXU_UPDATED === VERSION;
      if (hexuTag !== undefined && !hexuChanged && (await locked(() => updateHexu(hexuTag)))) {
        if (only === "hexu") {
          hexuChanged = true;
        } else {
          const env = { ...process.env, HEXU_UPDATED: hexuTag };
          const next = spawnSync(SELF, process.argv.slice(2), { stdio: "inherit", env });
          if (next.status === null) fail("io", `cannot run the new ${SELF}`, "run it again: hexu update");
          process.exit(next.status);
        }
      }

      let paseoChanged = false;
      let hexuUiChanged = false;
      let pluginsChanged = false;
      const preserveExistingHome = needDaemon && isUnmigratedExistingPaseoHome(directory);
      if (only === "hexu-ui") {
        hexuUiChanged = await locked(() => updateUiOnly(uiTag, appImage));
      } else if (only === "hexud") {
        const res = await locked(async () => {
          const updated = await install(tag, {
            appImage: false,
            includeUi: false,
            skipNewAlias: preserveExistingHome,
          });
          const pluginsSync = syncActiveReleasePlugins(directory, tag);
          return { ...updated, pluginsChanged: pluginsSync?.changed === true };
        });
        paseoChanged = res.paseoChanged;
        pluginsChanged = res.pluginsChanged;
      } else if (only === undefined) {
        const res = await locked(async () => {
          const updated = await install(tag, {
            appImage,
            includeUi: true,
            uiTag,
            skipNewAlias: preserveExistingHome,
          });
          const pluginsSync = syncActiveReleasePlugins(directory, tag);
          return { ...updated, pluginsChanged: pluginsSync?.changed === true };
        });
        paseoChanged = res.paseoChanged;
        hexuUiChanged = res.hexuUiChanged;
        pluginsChanged = res.pluginsChanged;
      }

      let daemonApplied = false;
      if (args.apply === "true" && (paseoChanged || pluginsChanged)) {
        const binary = installedPaseo();
        if (binary !== undefined) {
          daemonApplied = await locked(async () => {
            const observed = observeDaemon(binary, home);
            if (!observed.daemon.running || observed.daemon.pid === null) return false;
            const exe = processExecutable(observed.daemon.pid);
            const belongsHere =
              !observed.desktop &&
              (exe === null || Boolean(existsSync(OPT) && executableRelease(exe, realpathSync(OPT))));
            if (!belongsHere) {
              warn("running daemon belongs to another installation; skipping automatic handover");
              return false;
            }
            const optReal = existsSync(OPT) ? realpathSync(OPT) : null;
            const runningSupervisorRelease = exe && optReal ? executableRelease(exe, optReal) : undefined;
            const needsFullRestart =
              (runningSupervisorRelease !== undefined && runningSupervisorRelease !== currentRelease()) ||
              (paseoChanged && runningSupervisorRelease === undefined);
            if (needsFullRestart) {
              restart(binary, home, () => {}, { previousBinary: exe ?? undefined });
            } else {
              reload(binary, home, () => {});
            }
            return true;
          });
        }
      }

      const line = (name: string, changed: boolean, targetTag: string) =>
        `${name} ${changed ? "updated to" : "is up to date:"} ${targetTag}`;
      const lines: string[] = [];
      if (needHexu) {
        lines.push(hexuTag === undefined ? `hexu: ${VERSION} (no standalone release found)` : line("hexu", hexuChanged, hexuChanged ? hexuTag : VERSION));
      }
      if (needDaemon) lines.push(line("Paseo", paseoChanged, tag));
      if (needUi) lines.push(line("hexu-ui", hexuUiChanged, uiTag));
      if (daemonApplied) lines.push("daemon handed over to the updated release");
      result(
        {
          tag,
          hexu_tag: hexuTag ?? null,
          hexu_ui_tag: needUi ? uiTag : null,
          hexu_changed: hexuChanged,
          paseo_changed: paseoChanged,
          hexu_ui_changed: hexuUiChanged,
          daemon_applied: daemonApplied,
          changed: hexuChanged || paseoChanged || hexuUiChanged || pluginsChanged || daemonApplied,
        },
        lines.join("\n"),
      );
      if ((paseoChanged || pluginsChanged) && !daemonApplied) {
        note("hand over a running daemon without interrupting agents with hexu reload (worker) or hexu restart (full)");
      }
      return;
    }
    case "remove": {
      const changed = await locked(async () => remove());
      result({ path: OPT, changed }, changed ? `removed ${OPT}; ~/.paseo, ~/.hexu and hexu stay` : `nothing to remove in ${OPT}`);
      return;
    }
    case "status":
      return await status(directory, home);
    case "doctor":
      return doctor(directory, home);
    case "migrate": {
      const fix = args.fix === "true" || args.apply === "true";
      const yes = args.yes === "true";
      const dryRun = args["dry-run"] === "true";
      const includeDaemon = args["include-daemon"] === "true";
      const installService = args["install-service"] === "true";
      const ctx = defaultMigrateContext(PREFIX, directory);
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
        if (!item) fail("not_found", args.tag ? `no retained release matches ${args.tag}` : "no previous release", "see: hexu releases");
        if (!item.active) {
          activateRelease(item.directory, { skipNewAlias: isUnmigratedExistingPaseoHome(directory) });
          syncActiveReleasePlugins(directory, item.tag ?? item.directory);
          note("switch a running daemon with hexu restart");
        }
        return result({ ...item, active: true, rollback: false, changed: !item.active }, `active release: ${item.tag ?? item.directory}`);
      });
    case "prune":
      if (args["dry-run"]) return prune(true);
      return locked(async () => prune(false));
    case "plugins sync":
      return locked(async () => {
        neededPaseo();
        const release = currentRelease()!;
        const releaseDir = join(OPT, release);
        const tag = installedTag() ?? null;
        const sync = syncBundledPlugins({ releaseDir, paseoHome: directory, tag: tag ?? release });
        for (const warning of sync.warnings) warn(warning);
        const lines: string[] = [];
        if (sync.seeded.length > 0) lines.push(`seeded: ${sync.seeded.join(", ")}`);
        if (sync.updated.length > 0) lines.push(`updated: ${sync.updated.join(", ")}`);
        if (sync.unchanged.length > 0) lines.push(`up to date: ${sync.unchanged.join(", ")}`);
        if (sync.skippedUser.length > 0) lines.push(`preserved user-installed: ${sync.skippedUser.join(", ")}`);
        if (sync.skippedRemoved.length > 0) lines.push(`skipped removed: ${sync.skippedRemoved.join(", ")}`);
        if (lines.length === 0) lines.push("no bundled plugins in the active release");
        result(
          {
            home: directory,
            release,
            tag,
            seeded: sync.seeded,
            updated: sync.updated,
            unchanged: sync.unchanged,
            skipped_user: sync.skippedUser,
            skipped_removed: sync.skippedRemoved,
            changed: sync.changed,
          },
          lines.join("\n"),
        );
        if (sync.changed) note("switch a running daemon to the synced plugins with hexu restart");
      });
    case "start":
    case "stop":
    case "reload":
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
            fail("conflict", `daemon PID ${pid} for ${directory} belongs to another installation`, `review hexu doctor first; use hexu ${command} --force to proceed`);
          }
        };
        if (command === "start") reportTarget();
        if (command === "reload") {
          const reloaded = reload(binary, home, check);
          endpoint = reloaded.daemon.listen ?? endpoint;
          return result(
            { ...reloaded.daemon, previous_worker_pid: reloaded.previous_worker_pid, worker_pid: reloaded.worker_pid, home: directory, endpoint, changed: true },
            `home: ${directory}\nendpoint: ${endpoint}\n${daemonText(reloaded.daemon)}`,
          );
        }
        const { daemon, changed } = command === "start" ? start(binary, home)
          : command === "stop" ? stop(binary, home, check)
          : { daemon: restart(binary, home, check), changed: true };
        endpoint = daemon.listen ?? endpoint;
        return result({ ...daemon, home: directory, endpoint, changed }, `home: ${directory}\nendpoint: ${endpoint}\n${daemonText(daemon)}`);
      });
    case "ssh": {
      if (args.list === "true") {
        const listReport = parseSshConfig(args.config, HOME_DIR);
        return result(listReport, formatSshListText(listReport));
      }
      if (!args.host) {
        fail("usage", "missing <host>", "usage: hexu ssh <host> [options] or hexu ssh --list");
      }
      const ui = installedUi();
      const interactive = outputFormat() === "text" && Boolean(process.stdout.isTTY);
      const ctx = defaultSshContext({
        paseoHome: directory,
        sshConfigPath: args.config,
        interactive,
        hexuUiPath: ui?.executable ?? null,
        onNote: (msg) => note(msg),
      });
      const sshReport = await runSshConnect(ctx, {
        host: args.host,
        bootstrap: args.bootstrap === "true",
        localPort: args.port !== undefined ? Number(args.port) : undefined,
        remotePort: args["remote-port"] !== undefined ? Number(args["remote-port"]) : undefined,
        noOpen: args["no-open"] === "true",
        sshConfigPath: args.config,
      });
      return result(sshReport, formatSshConnectText(sshReport));
    }
    case "config list": {
      const saved = savedConfig();
      const config = daemonConfig(directory);
      const items = [
        ...Object.keys(SETTINGS).map((name) => settingRow(name, saved)),
        ...Object.keys(DAEMON_SETTINGS).map((name) => daemonSetting(name as DaemonSettingName, config)),
      ];
      const text = items.map((item) => {
        const value = item.value === item.default ? `${item.value} (default)` : item.value;
        return `${item.name.padEnd(18)} ${value.padEnd(15)} ${item.description}`;
      });
      result({ items, path: CONFIG }, text.join("\n"));
      note("\nchange a setting with hexu config set");
      return;
    }
    case "config get":
    case "config set":
    case "config unset": {
      const name = args.name!;
      checkSetting(name);
      if (Object.hasOwn(DAEMON_SETTINGS, name)) {
        const setting = name as DaemonSettingName;
        const row = daemonSetting(setting, daemonConfig(directory));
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
        ? "hexu stop closes agents and terminals. Run hexu stop followed by hexu start to apply mounts to all workers"
        : "a running daemon keeps its limits until: hexu restart");
      return;
    }
    case "term list": {
      await termList({ home: directory, host: args.host, workspace: args.workspace });
      return;
    }
    case "term run": {
      await termRun({
        home: directory,
        host: args.host,
        label: args.label,
        cwd: args.cwd,
        workspace: args.workspace,
        command: words,
      });
      return;
    }
    case "term wait": {
      const waited = await termWait({
        home: directory,
        host: args.host,
        target: args.target!,
        timeoutSec: args.timeout === undefined ? undefined : Number(args.timeout),
      });
      if (waited.exit_code !== 0) process.exit(waited.exit_code);
      return;
    }
    case "term capture": {
      await termCapture({
        home: directory,
        host: args.host,
        target: args.target!,
        lines: args.lines === undefined ? undefined : Number(args.lines),
        raw: args.raw === "true",
      });
      return;
    }
    case "term send": {
      await termSend({
        home: directory,
        host: args.host,
        target: args.target!,
        text: words,
        literal: args.literal === "true",
      });
      return;
    }
    case "term attach": {
      const attached = await termAttach({
        home: directory,
        host: args.host,
        target: args.target!,
      });
      if (!attached.detached && attached.exit_code !== 0) process.exit(attached.exit_code);
      return;
    }
    case "term kill": {
      await termKill({
        home: directory,
        host: args.host,
        target: args.target,
        orphans: args.orphans === "true",
        dryRun: args["dry-run"] === "true",
        workspace: args.workspace,
      });
      return;
    }
    case "events": {
      await streamEvents({
        home: directory,
        host: args.host,
        type: args.type,
        agent: args.agent,
        workspace: args.workspace,
      });
      return;
    }
    case "schema":
      return console.log(JSON.stringify(schema(words, VERSION), null, 2));
    case "help":
      return console.log(help(words, PREFIX));
    case "version":
      return console.log(VERSION);
  }
}

let command = "";
const recordCrash = watchCrashes(VERSION, report, () => command);
try {
  const invocation = parse(process.argv.slice(2));
  command = invocation.command;
  await run(invocation);
} catch (error) {
  report(error, () => recordCrash(error));
}
