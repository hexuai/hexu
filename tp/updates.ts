import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, lstatSync, mkdirSync, readFileSync, readlinkSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fail } from "./errors.ts";
import { flushDir, flushFile } from "./files.ts";

export const MAC_APP_NAME = "TurboPaseo.app";
export const LEGACY_MAC_APP_NAME = "TPUI.app";
export const MAC_APP_EXECUTABLE = "TPUI";

export type UpdateTarget = "tp" | "paseo-tp" | "tpui";

/** Maps CLI `--only` aliases (`ui`, `daemon`) onto canonical component targets. */
export function normalizeUpdateTarget(raw: string | undefined): UpdateTarget | undefined {
  if (raw === undefined) return undefined;
  if (raw === "ui" || raw === "tpui") return "tpui";
  if (raw === "daemon" || raw === "paseo-tp") return "paseo-tp";
  if (raw === "tp") return "tp";
  return undefined;
}

export interface GitHubReleaseAsset {
  name: string;
}

export interface GitHubRelease {
  tag_name: string;
  draft?: boolean;
  prerelease?: boolean;
  assets?: GitHubReleaseAsset[];
}

const VALID_TAG_RE = /^[A-Za-z0-9._-]+$/;

export function isValidReleaseTag(tag: string): boolean {
  return typeof tag === "string" && tag.length > 0 && VALID_TAG_RE.test(tag);
}

export function isTpuiTag(tag: string): boolean {
  return tag.startsWith("tpui-v");
}

export function isTpTag(tag: string): boolean {
  return /^tp-v\d+\.\d+\.\d+(-[1-9]\d*)?$/.test(tag);
}

export function isDaemonTag(tag: string): boolean {
  return tag.startsWith("v") && isValidReleaseTag(tag);
}

function tagNumbers(tag: string): number[] {
  const numbers: number[] = [];
  let current = "";
  for (let i = 0; i < tag.length; i++) {
    const code = tag.charCodeAt(i);
    if (code >= 48 && code <= 57) {
      current += tag[i];
    } else if (current.length > 0) {
      numbers.push(Number(current));
      current = "";
    }
  }
  if (current.length > 0) numbers.push(Number(current));
  return numbers;
}

/** Compare versions within a component. Dedicated tags outrank all bundled releases. */
export function compareReleaseTags(a: string, b: string): number {
  const trackA = isTpuiTag(a) || isTpTag(a) ? 1 : 0;
  const trackB = isTpuiTag(b) || isTpTag(b) ? 1 : 0;
  if (trackA !== trackB) return trackA - trackB;
  const numsA = tagNumbers(a);
  const numsB = tagNumbers(b);
  const len = Math.min(numsA.length, numsB.length);
  for (let i = 0; i < len; i++) {
    if (numsA[i] !== numsB[i]) return numsA[i] - numsB[i];
  }
  return numsA.length - numsB.length;
}

export function isNewerTag(tag: string, than: string): boolean {
  return compareReleaseTags(tag, than) > 0;
}

function hasAsset(release: GitHubRelease, assetName: string): boolean {
  const assets = release.assets;
  if (!Array.isArray(assets)) return false;
  for (let i = 0; i < assets.length; i++) {
    if (assets[i]?.name === assetName) return true;
  }
  return false;
}

function hasAnyAsset(release: GitHubRelease, assetNames: string[]): boolean {
  for (let i = 0; i < assetNames.length; i++) {
    if (hasAsset(release, assetNames[i])) return true;
  }
  return false;
}

function newestRelease(releases: GitHubRelease[], assets: string[], target: UpdateTarget): string | undefined {
  let best: string | undefined;
  for (let i = 0; i < releases.length; i++) {
    const rel = releases[i];
    if (!rel || rel.draft || rel.prerelease || !isValidReleaseTag(rel.tag_name)) continue;
    const tag = rel.tag_name;
    if (target === "tp") {
      if (!isTpTag(tag)) continue;
    } else if (!isDaemonTag(tag) && !(target === "tpui" && isTpuiTag(tag))) continue;
    if (hasAnyAsset(rel, assets) && (best === undefined || isNewerTag(tag, best))) best = tag;
  }
  return best;
}

export function selectLatestTpRelease(releases: GitHubRelease[], tpAsset: string): string | undefined {
  return newestRelease(releases, [tpAsset], "tp");
}

export function selectLatestUiRelease(releases: GitHubRelease[], uiAsset: string): string | undefined {
  return newestRelease(releases, [uiAsset], "tpui");
}

export function selectLatestDaemonRelease(releases: GitHubRelease[], daemonAssets: string[]): string | undefined {
  return newestRelease(releases, daemonAssets, "paseo-tp");
}

export function resolveReleaseTags(input: {
  releases?: GitHubRelease[];
  fallbackLatest?: string;
  tpAsset?: string;
  uiAsset?: string;
  daemonAssets: string[];
}): { tpTag: string | undefined; daemonTag: string | undefined; uiTag: string | undefined } {
  const fallbackDaemon = input.fallbackLatest !== undefined && isDaemonTag(input.fallbackLatest)
    ? input.fallbackLatest : undefined;
  const tpTag = input.tpAsset !== undefined && input.releases !== undefined
    ? selectLatestTpRelease(input.releases, input.tpAsset) : undefined;
  const fromListDaemon =
    input.releases !== undefined ? selectLatestDaemonRelease(input.releases, input.daemonAssets) : undefined;
  let daemonTag = fallbackDaemon;
  if (fromListDaemon !== undefined && (daemonTag === undefined || isNewerTag(fromListDaemon, daemonTag))) {
    daemonTag = fromListDaemon;
  }

  let uiTag =
    input.releases !== undefined && input.uiAsset !== undefined
      ? selectLatestUiRelease(input.releases, input.uiAsset)
      : undefined;
  if (uiTag === undefined) {
    uiTag = daemonTag;
  }

  return { tpTag, daemonTag, uiTag };
}

export type UiInstallKind =
  | "tp-binary"
  | "tp-appimage"
  | "standalone-appimage"
  | "tp-windows"
  | "standalone-windows"
  | "macos-app";

export interface InstalledUi {
  kind: UiInstallKind;
  path: string;
  asset: string;
  tag?: string;
  sha256?: string;
}

export interface UiAssetSpec {
  asset: string;
  storedName: string;
  isAppImage: boolean;
  isMacDmg: boolean;
  isWindowsExe: boolean;
}

export interface UpdateCheckReport {
  tag: string;
  tp_tag: string | null;
  tpui_tag: string | null;
  current_tag: string | null;
  current_tpui_tag: string | null;
  tp_version: string;
  tp_update_available: boolean;
  paseo_update_available: boolean;
  tpui_update_available: boolean;
  update_available: boolean;
  only: UpdateTarget | null;
}

export function sha256Bytes(bytes: Uint8Array): string {
  return createHash("sha256").update(bytes).digest("hex");
}

export function sha256File(path: string): string | undefined {
  if (!existsSync(path)) return undefined;
  try {
    return sha256Bytes(readFileSync(path));
  } catch {
    return undefined;
  }
}

/** Untagged builds use the version from tp/VERSION. */
export function newerTpRelease(tag: string, current: string): boolean {
  const installed = /^\d+\.\d+\.\d+$/.test(current) ? "tp-v" + current : current;
  return isTpTag(tag) && isNewerTag(tag, installed);
}

/** Windows keeps running executables mapped. Keep the old tp until the next update. */
export function replaceExecutable(target: string, staged: string, running = false): void {
  flushFile(staged);
  if (process.platform !== "win32") {
    chmodSync(staged, 0o755);
    renameSync(staged, target);
    flushDir(dirname(target));
    return;
  }
  const old = target + ".old";
  rmSync(old, { force: true });
  if (existsSync(target)) renameSync(target, old);
  try {
    renameSync(staged, target);
  } catch (error) {
    if (existsSync(old) && !existsSync(target)) renameSync(old, target);
    throw error;
  }
  if (!running) rmSync(old, { force: true });
}

/** Smoke-test the verified file on the same filesystem as the installed executable. */
export function replaceTp(self: string, bytes: Uint8Array, expected: string, tag: string): void {
  const stage = self + "." + process.pid + ".new";
  mkdirSync(stage, { mode: 0o700 });
  try {
    const staged = join(stage, basename(self));
    writeFileSync(staged, bytes, { flag: "wx", mode: 0o700 });
    if (sha256File(staged) !== expected) fail("checksum", "checksum mismatch for tp");
    if (process.platform !== "win32") chmodSync(staged, 0o700);
    const probe = spawnSync(staged, ["--version"], { encoding: "utf8", timeout: 10000 });
    if (probe.status !== 0 || probe.stdout.trim() !== tag) fail("io", "downloaded tp failed its version check");
    replaceExecutable(self, staged, true);
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}

/** Resolves the GitHub release asset name for `tpui` on `host`. */
export function uiAssetSpec(host: string, preferAppImage: boolean): UiAssetSpec | undefined {
  if (host === "linux-x64") {
    if (preferAppImage) {
      return {
        asset: "tpui-linux-x64.AppImage",
        storedName: "tpui.AppImage",
        isAppImage: true,
        isMacDmg: false,
        isWindowsExe: false,
      };
    }
    return {
      asset: "tpui-linux-x64",
      storedName: "tpui",
      isAppImage: false,
      isMacDmg: false,
      isWindowsExe: false,
    };
  }
  if (host === "windows-x64") {
    return {
      asset: "tpui-windows-x64.exe",
      storedName: "tpui.exe",
      isAppImage: false,
      isMacDmg: false,
      isWindowsExe: true,
    };
  }
  if (host === "darwin-arm64" || host === "darwin-x64") {
    return {
      asset: "tpui-macos.dmg",
      storedName: MAC_APP_NAME,
      isAppImage: false,
      isMacDmg: true,
      isWindowsExe: false,
    };
  }
  return undefined;
}

function readSmallText(path: string): string | undefined {
  if (!existsSync(path)) return undefined;
  try {
    const value = readFileSync(path, "utf8").trim();
    return value.length > 0 ? value : undefined;
  } catch {
    return undefined;
  }
}

function readMacRecord(optDir: string): { tag?: string; sha256?: string; path?: string } {
  const file = join(optDir, "tpui-macos.json");
  if (!existsSync(file)) return {};
  try {
    const parsed = JSON.parse(readFileSync(file, "utf8"));
    return {
      tag: typeof parsed?.tag === "string" ? parsed.tag : undefined,
      sha256: typeof parsed?.sha256 === "string" ? parsed.sha256 : undefined,
      path: typeof parsed?.path === "string" ? parsed.path : undefined,
    };
  } catch {
    return {};
  }
}

function readSymlinkSafe(path: string): string | undefined {
  try {
    return lstatSync(path).isSymbolicLink() ? readlinkSync(path) : undefined;
  } catch {
    return undefined;
  }
}

export interface DetectUiOptions {
  host: string;
  prefix: string;
  homeDir: string;
  currentRelease?: string;
  currentTag?: string;
  envAppImagePath?: string;
  macApplicationsDirs?: string[];
}

/** Finds an existing TPUI installation managed by or beside `tp`. */
export function detectInstalledUi(opts: DetectUiOptions): InstalledUi | undefined {
  const opt = join(opts.prefix, "opt", "turbopaseo");
  const bin = join(opts.prefix, "bin");
  const releaseDir = opts.currentRelease ? join(opt, opts.currentRelease) : undefined;

  if (opts.host === "linux-x64") {
    if (releaseDir !== undefined) {
      const appImage = join(releaseDir, "tpui.AppImage");
      if (existsSync(appImage)) {
        return {
          kind: "tp-appimage",
          path: appImage,
          asset: "tpui-linux-x64.AppImage",
          tag: readSmallText(join(releaseDir, ".tp-tpui-tag")) ?? opts.currentTag,
          sha256: sha256File(appImage),
        };
      }
      const binary = join(releaseDir, "tpui");
      if (existsSync(binary)) {
        return {
          kind: "tp-binary",
          path: binary,
          asset: "tpui-linux-x64",
          tag: readSmallText(join(releaseDir, ".tp-tpui-tag")) ?? opts.currentTag,
          sha256: sha256File(binary),
        };
      }
    }
    const standaloneDir = join(opt, "tpui");
    for (const [name, kind, asset] of [
      ["tpui.AppImage", "tp-appimage", "tpui-linux-x64.AppImage"],
      ["tpui", "tp-binary", "tpui-linux-x64"],
    ] as const) {
      const file = join(standaloneDir, name);
      if (existsSync(file)) {
        return {
          kind,
          path: file,
          asset,
          tag: readSmallText(join(standaloneDir, ".tp-tpui-tag")),
          sha256: sha256File(file),
        };
      }
    }
    const appImageCandidates: string[] = [];
    if (opts.envAppImagePath) appImageCandidates.push(opts.envAppImagePath);
    const linkTarget = readSymlinkSafe(join(bin, "tpui"));
    if (linkTarget !== undefined && linkTarget.endsWith(".AppImage") && !linkTarget.startsWith(opt + "/")) {
      appImageCandidates.push(linkTarget);
    }
    appImageCandidates.push(join(bin, "tpui.AppImage"), join(bin, "tpui-linux-x64.AppImage"));
    for (const candidate of appImageCandidates) {
      if (existsSync(candidate)) {
        try {
          if (lstatSync(candidate).isFile()) {
            return {
              kind: "standalone-appimage",
              path: candidate,
              asset: "tpui-linux-x64.AppImage",
              sha256: sha256File(candidate),
            };
          }
        } catch {
          // ignore unreadable candidate
        }
      }
    }
    return undefined;
  }

  if (opts.host === "windows-x64") {
    if (releaseDir !== undefined) {
      const exe = join(releaseDir, "tpui.exe");
      if (existsSync(exe)) {
        return {
          kind: "tp-windows",
          path: exe,
          asset: "tpui-windows-x64.exe",
          tag: readSmallText(join(releaseDir, ".tp-tpui-tag")) ?? opts.currentTag,
          sha256: sha256File(exe),
        };
      }
    }
    const standalone = join(opt, "tpui", "tpui.exe");
    if (existsSync(standalone)) {
      return {
        kind: "standalone-windows",
        path: standalone,
        asset: "tpui-windows-x64.exe",
        tag: readSmallText(join(opt, "tpui", ".tp-tpui-tag")),
        sha256: sha256File(standalone),
      };
    }
    return undefined;
  }

  if (opts.host === "darwin-arm64" || opts.host === "darwin-x64") {
    const dirs = opts.macApplicationsDirs ?? ["/Applications", join(opts.homeDir, "Applications")];
    const record = readMacRecord(opt);
    if (record.path && existsSync(record.path)) {
      if (basename(record.path) === LEGACY_MAC_APP_NAME) {
        const migrated = join(dirname(record.path), MAC_APP_NAME);
        if (existsSync(migrated)) {
          return {
            kind: "macos-app",
            path: migrated,
            asset: "tpui-macos.dmg",
            tag: undefined,
            sha256: undefined,
          };
        }
      }
      return {
        kind: "macos-app",
        path: record.path,
        asset: "tpui-macos.dmg",
        tag: record.tag,
        sha256: record.sha256,
      };
    }
    for (const appName of [MAC_APP_NAME, LEGACY_MAC_APP_NAME]) {
      for (const dir of dirs) {
        const bundle = join(dir, appName);
        if (existsSync(bundle)) {
          return {
            kind: "macos-app",
            path: bundle,
            asset: "tpui-macos.dmg",
            tag: record.path === bundle ? record.tag : undefined,
            sha256: record.path === bundle ? record.sha256 : undefined,
          };
        }
      }
    }
    return undefined;
  }

  return undefined;
}

function isWritableDir(dir: string): boolean {
  try {
    if (!statSync(dir).isDirectory()) return false;
  } catch {
    return false;
  }
  const probe = join(dir, `.turbopaseo-write-check.${process.pid}`);
  try {
    mkdirSync(probe);
    rmSync(probe, { recursive: true, force: true });
    return true;
  } catch {
    return false;
  }
}

/** Chooses the target `.app` path on macOS when installing or updating `TurboPaseo.app`. */
export function macAppTarget(
  homeDir: string,
  existing?: InstalledUi,
  systemApplicationsDir = "/Applications",
): string {
  if (existing?.kind === "macos-app") {
    if (basename(existing.path) === LEGACY_MAC_APP_NAME) {
      return join(dirname(existing.path), MAC_APP_NAME);
    }
    return existing.path;
  }
  if (isWritableDir(systemApplicationsDir)) {
    return join(systemApplicationsDir, MAC_APP_NAME);
  }
  return join(homeDir, "Applications", MAC_APP_NAME);
}

/** Finds the macOS `.app` bundle inside a mounted DMG (`TurboPaseo.app`, or legacy `TPUI.app`). */
export function findMacDmgBundle(mountDir: string): string | undefined {
  for (const name of [MAC_APP_NAME, LEGACY_MAC_APP_NAME]) {
    const bundle = join(mountDir, name);
    if (existsSync(bundle)) return bundle;
  }
  return undefined;
}

/** Returns the legacy `TPUI.app` path to remove after `target` is installed, if any. */
export function legacyMacAppPath(target: string, existing?: InstalledUi): string | undefined {
  if (existing?.kind === "macos-app" && existing.path !== target && basename(existing.path) === LEGACY_MAC_APP_NAME) {
    return existing.path;
  }
  if (basename(target) === MAC_APP_NAME) {
    const sibling = join(dirname(target), LEGACY_MAC_APP_NAME);
    if (existsSync(sibling)) return sibling;
  }
  return undefined;
}

/** Computes a Windows `.cmd` launcher body owned by `tp`. */
export function windowsShimText(binary: string): string {
  return `@echo off\r\nREM turbopaseo\r\n"${binary}" %*\r\n`;
}

/** Reads the target executable from a `tp`-managed Windows `.cmd` shim.
 * Returns `undefined` when absent and `""` when present but not owned by `tp`. */
export function windowsUiShimTarget(link: string, optDir: string): string | undefined {
  if (!existsSync(link)) return undefined;
  try {
    if (!lstatSync(link).isFile()) return "";
    const text = readFileSync(link, "utf8");
    const target = /^@echo off\r\nREM turbopaseo\r\n"([^"]+)" %\*\r\n$/.exec(text)?.[1];
    if (!target || dirname(dirname(target)) !== optDir) return "";
    return basename(target) === "tpui.exe" ? target : "";
  } catch {
    return "";
  }
}

/** Evaluates `tp update --check` from fetched release checksums and local state. */
export function buildUpdateCheckReport(input: {
  latestTag: string;
  latestTpTag?: string;
  latestUiTag?: string;
  currentTag: string | undefined;
  tpVersion: string;
  hasPaseo: boolean;
  selfSha256: string | undefined;
  remoteTpSha256: string | undefined;
  installedUi: InstalledUi | undefined;
  remoteUiSha256: string | undefined;
  uiSupported: boolean;
  only: UpdateTarget | undefined;
}): UpdateCheckReport {
  const latestUiTag = input.latestUiTag ?? input.latestTag;
  const checkTp = input.only === undefined || input.only === "tp";
  const checkPaseo = input.only === undefined || input.only === "paseo-tp";
  const checkUi = input.only === undefined || input.only === "tpui";

  const tpUpdate =
    checkTp &&
    input.latestTpTag !== undefined &&
    newerTpRelease(input.latestTpTag, input.tpVersion) &&
    input.remoteTpSha256 !== undefined &&
    input.selfSha256 !== undefined &&
    input.remoteTpSha256 !== input.selfSha256;

  const paseoUpdate = checkPaseo && (!input.hasPaseo || input.currentTag !== input.latestTag);

  let uiUpdate = false;
  if (checkUi && input.uiSupported && input.remoteUiSha256 !== undefined) {
    if (input.installedUi === undefined) {
      // On Linux/Windows x64, `tp install`/`tp update` includes tpui when installing Paseo.
      // When `--only tpui` / `--only ui` is requested explicitly, an absent tpui is also installable.
      uiUpdate = input.only === "tpui" || !input.hasPaseo;
    } else if (input.installedUi.tag !== undefined && isNewerTag(input.installedUi.tag, latestUiTag)) {
      // Never offer a downgrade when a fallback tag is older than an already-installed tpui-v* build.
      uiUpdate = false;
    } else if (input.installedUi.sha256 !== undefined) {
      uiUpdate = input.installedUi.sha256 !== input.remoteUiSha256;
    } else {
      uiUpdate = input.installedUi.tag !== latestUiTag;
    }
  }

  return {
    tag: input.latestTag,
    tp_tag: input.latestTpTag ?? null,
    tpui_tag: checkUi ? latestUiTag : null,
    current_tag: input.currentTag ?? null,
    current_tpui_tag: input.installedUi?.tag ?? null,
    tp_version: input.tpVersion,
    tp_update_available: tpUpdate,
    paseo_update_available: paseoUpdate,
    tpui_update_available: uiUpdate,
    update_available: tpUpdate || paseoUpdate || uiUpdate,
    only: input.only ?? null,
  };
}

export function formatUpdateCheckText(report: UpdateCheckReport): string {
  const lines: string[] = [];
  if (report.only === "tp") {
    lines.push(`latest tp release: ${report.tp_tag ?? "unavailable"}`);
  } else if (report.only === "tpui") {
    lines.push(`latest tpui release: ${report.tpui_tag}`);
  } else if (report.only === null && report.tpui_tag !== report.tag) {
    lines.push(`latest release: ${report.tag} (tpui: ${report.tpui_tag})`);
  } else {
    lines.push(`latest release: ${report.tag}`);
  }
  const state = (available: boolean, current: string, targetTag: string) =>
    available ? `update available (${current} -> ${targetTag})` : `up to date (${current})`;
  if (report.only === null || report.only === "tp") {
    const status = report.tp_tag === null
      ? `${report.tp_version} (no standalone release found)`
      : state(report.tp_update_available, report.tp_version, report.tp_tag);
    lines.push(`tp: ${status}`);
  }
  if (report.only === null || report.only === "paseo-tp") {
    lines.push(`paseo-tp: ${state(report.paseo_update_available, report.current_tag ?? "not installed", report.tag)}`);
  }
  if (report.only === null || report.only === "tpui") {
    const currentUi = report.current_tpui_tag;
    if (report.tpui_update_available) {
      lines.push(
        `tpui: update available (${currentUi !== null ? `${currentUi} -> ${report.tpui_tag}` : `-> ${report.tpui_tag}`})`,
      );
    } else {
      lines.push(`tpui: ${currentUi !== null ? `up to date (${currentUi})` : "up to date"}`);
    }
  }
  return lines.join("\n");
}
