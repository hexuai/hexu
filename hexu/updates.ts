import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, lstatSync, mkdirSync, readFileSync, readlinkSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fail } from "./errors.ts";
import { flushDir, flushFile } from "./files.ts";

export const MAC_APP_NAME = "hexu.app";
export const LEGACY_MAC_APP_NAME = "hexu.app";
export const MAC_APP_EXECUTABLE = "hexu";

export type UpdateTarget = "hexu" | "hexud" | "hexu-ui";

/** Maps CLI `--only` aliases (`ui`, `daemon`) onto canonical component targets. */
export function normalizeUpdateTarget(raw: string | undefined): UpdateTarget | undefined {
  if (raw === undefined) return undefined;
  if (raw === "ui" || raw === "hexu-ui") return "hexu-ui";
  if (raw === "daemon" || raw === "hexud") return "hexud";
  if (raw === "hexu") return "hexu";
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

export function isHexuUiTag(tag: string): boolean {
  return tag.startsWith("hexu-ui-v");
}

export function isHexuTag(tag: string): boolean {
  return /^hexu-v\d+\.\d+\.\d+(-[1-9]\d*)?$/.test(tag);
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
  const trackA = isHexuUiTag(a) || isHexuTag(a) ? 1 : 0;
  const trackB = isHexuUiTag(b) || isHexuTag(b) ? 1 : 0;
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
    if (target === "hexu") {
      if (!isHexuTag(tag)) continue;
    } else if (!isDaemonTag(tag) && !(target === "hexu-ui" && isHexuUiTag(tag))) continue;
    if (hasAnyAsset(rel, assets) && (best === undefined || isNewerTag(tag, best))) best = tag;
  }
  return best;
}

export function selectLatestHexuRelease(releases: GitHubRelease[], hexuAsset: string): string | undefined {
  return newestRelease(releases, [hexuAsset], "hexu");
}

export function selectLatestUiRelease(releases: GitHubRelease[], uiAsset: string): string | undefined {
  return newestRelease(releases, [uiAsset], "hexu-ui");
}

export function selectLatestDaemonRelease(releases: GitHubRelease[], daemonAssets: string[]): string | undefined {
  return newestRelease(releases, daemonAssets, "hexud");
}

export function resolveReleaseTags(input: {
  releases?: GitHubRelease[];
  fallbackLatest?: string;
  hexuAsset?: string;
  uiAsset?: string;
  daemonAssets: string[];
}): { hexuTag: string | undefined; daemonTag: string | undefined; uiTag: string | undefined } {
  const fallbackDaemon = input.fallbackLatest !== undefined && isDaemonTag(input.fallbackLatest)
    ? input.fallbackLatest : undefined;
  const hexuTag = input.hexuAsset !== undefined && input.releases !== undefined
    ? selectLatestHexuRelease(input.releases, input.hexuAsset) : undefined;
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

  return { hexuTag, daemonTag, uiTag };
}

export type UiInstallKind =
  | "hexu-binary"
  | "hexu-appimage"
  | "standalone-appimage"
  | "hexu-windows"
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
  hexu_tag: string | null;
  hexu_ui_tag: string | null;
  current_tag: string | null;
  current_hexu_ui_tag: string | null;
  hexu_version: string;
  hexu_update_available: boolean;
  paseo_update_available: boolean;
  hexu_ui_update_available: boolean;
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

/** Untagged builds use the version from hexu/VERSION. */
export function newerHexuRelease(tag: string, current: string): boolean {
  const installed = /^\d+\.\d+\.\d+$/.test(current) ? "hexu-v" + current : current;
  return isHexuTag(tag) && isNewerTag(tag, installed);
}

/** Windows keeps running executables mapped. Keep the old hexu until the next update. */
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
export function replaceHexu(self: string, bytes: Uint8Array, expected: string, tag: string): void {
  const stage = self + "." + process.pid + ".new";
  mkdirSync(stage, { mode: 0o700 });
  try {
    const staged = join(stage, basename(self));
    writeFileSync(staged, bytes, { flag: "wx", mode: 0o700 });
    if (sha256File(staged) !== expected) fail("checksum", "checksum mismatch for hexu");
    if (process.platform !== "win32") chmodSync(staged, 0o700);
    const probe = spawnSync(staged, ["--version"], { encoding: "utf8", timeout: 10000 });
    if (probe.status !== 0 || probe.stdout.trim() !== tag) fail("io", "downloaded hexu failed its version check");
    replaceExecutable(self, staged, true);
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}

/** Resolves the GitHub release asset name for `hexu-ui` on `host`. */
export function uiAssetSpec(host: string, preferAppImage: boolean): UiAssetSpec | undefined {
  if (host === "linux-x64") {
    if (preferAppImage) {
      return {
        asset: "hexu-ui-linux-x64.AppImage",
        storedName: "hexu-ui.AppImage",
        isAppImage: true,
        isMacDmg: false,
        isWindowsExe: false,
      };
    }
    return {
      asset: "hexu-ui-linux-x64",
      storedName: "hexu-ui",
      isAppImage: false,
      isMacDmg: false,
      isWindowsExe: false,
    };
  }
  if (host === "windows-x64") {
    return {
      asset: "hexu-ui-windows-x64.exe",
      storedName: "hexu-ui.exe",
      isAppImage: false,
      isMacDmg: false,
      isWindowsExe: true,
    };
  }
  if (host === "darwin-arm64" || host === "darwin-x64") {
    return {
      asset: "hexu-ui-macos.dmg",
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
  const file = join(optDir, "hexu-ui-macos.json");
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

/** Finds an existing hexu-ui installation managed by or beside `hexu`. */
export function detectInstalledUi(opts: DetectUiOptions): InstalledUi | undefined {
  const opt = join(opts.prefix, "opt", "hexu");
  const bin = join(opts.prefix, "bin");
  const releaseDir = opts.currentRelease ? join(opt, opts.currentRelease) : undefined;

  if (opts.host === "linux-x64") {
    if (releaseDir !== undefined) {
      const appImage = join(releaseDir, "hexu-ui.AppImage");
      if (existsSync(appImage)) {
        return {
          kind: "hexu-appimage",
          path: appImage,
          asset: "hexu-ui-linux-x64.AppImage",
          tag: readSmallText(join(releaseDir, ".hexu-ui-tag")) ?? opts.currentTag,
          sha256: sha256File(appImage),
        };
      }
      const binary = join(releaseDir, "hexu-ui");
      if (existsSync(binary)) {
        return {
          kind: "hexu-binary",
          path: binary,
          asset: "hexu-ui-linux-x64",
          tag: readSmallText(join(releaseDir, ".hexu-ui-tag")) ?? opts.currentTag,
          sha256: sha256File(binary),
        };
      }
    }
    const standaloneDir = join(opt, "hexu-ui");
    for (const [name, kind, asset] of [
      ["hexu-ui.AppImage", "hexu-appimage", "hexu-ui-linux-x64.AppImage"],
      ["hexu-ui", "hexu-binary", "hexu-ui-linux-x64"],
    ] as const) {
      const file = join(standaloneDir, name);
      if (existsSync(file)) {
        return {
          kind,
          path: file,
          asset,
          tag: readSmallText(join(standaloneDir, ".hexu-ui-tag")),
          sha256: sha256File(file),
        };
      }
    }
    const appImageCandidates: string[] = [];
    if (opts.envAppImagePath) appImageCandidates.push(opts.envAppImagePath);
    const linkTarget = readSymlinkSafe(join(bin, "hexu-ui"));
    if (linkTarget !== undefined && linkTarget.endsWith(".AppImage") && !linkTarget.startsWith(opt + "/")) {
      appImageCandidates.push(linkTarget);
    }
    appImageCandidates.push(join(bin, "hexu-ui.AppImage"), join(bin, "hexu-ui-linux-x64.AppImage"));
    for (const candidate of appImageCandidates) {
      if (existsSync(candidate)) {
        try {
          if (lstatSync(candidate).isFile()) {
            return {
              kind: "standalone-appimage",
              path: candidate,
              asset: "hexu-ui-linux-x64.AppImage",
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
      const exe = join(releaseDir, "hexu-ui.exe");
      if (existsSync(exe)) {
        return {
          kind: "hexu-windows",
          path: exe,
          asset: "hexu-ui-windows-x64.exe",
          tag: readSmallText(join(releaseDir, ".hexu-ui-tag")) ?? opts.currentTag,
          sha256: sha256File(exe),
        };
      }
    }
    const standalone = join(opt, "hexu-ui", "hexu-ui.exe");
    if (existsSync(standalone)) {
      return {
        kind: "standalone-windows",
        path: standalone,
        asset: "hexu-ui-windows-x64.exe",
        tag: readSmallText(join(opt, "hexu-ui", ".hexu-ui-tag")),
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
            asset: "hexu-ui-macos.dmg",
            tag: undefined,
            sha256: undefined,
          };
        }
      }
      return {
        kind: "macos-app",
        path: record.path,
        asset: "hexu-ui-macos.dmg",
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
            asset: "hexu-ui-macos.dmg",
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
  const probe = join(dir, `.hexu-write-check.${process.pid}`);
  try {
    mkdirSync(probe);
    rmSync(probe, { recursive: true, force: true });
    return true;
  } catch {
    return false;
  }
}

/** Chooses the target `.app` path on macOS when installing or updating `hexu.app`. */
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

/** Finds the macOS `.app` bundle inside a mounted DMG (`hexu.app`, or legacy `hexu-ui.app`). */
export function findMacDmgBundle(mountDir: string): string | undefined {
  for (const name of [MAC_APP_NAME, LEGACY_MAC_APP_NAME]) {
    const bundle = join(mountDir, name);
    if (existsSync(bundle)) return bundle;
  }
  return undefined;
}

/** Returns the legacy `hexu-ui.app` path to remove after `target` is installed, if any. */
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

/** Computes a Windows `.cmd` launcher body owned by `hexu`. */
export function windowsShimText(binary: string): string {
  return `@echo off\r\nREM hexu\r\n"${binary}" %*\r\n`;
}

/** Reads the target executable from a `hexu`-managed Windows `.cmd` shim.
 * Returns `undefined` when absent and `""` when present but not owned by `hexu`. */
export function windowsUiShimTarget(link: string, optDir: string): string | undefined {
  if (!existsSync(link)) return undefined;
  try {
    if (!lstatSync(link).isFile()) return "";
    const text = readFileSync(link, "utf8");
    const target = /^@echo off\r\nREM hexu\r\n"([^"]+)" %\*\r\n$/.exec(text)?.[1];
    if (!target || dirname(dirname(target)) !== optDir) return "";
    return basename(target) === "hexu-ui.exe" ? target : "";
  } catch {
    return "";
  }
}

/** Evaluates `hexu update --check` from fetched release checksums and local state. */
export function buildUpdateCheckReport(input: {
  latestTag: string;
  latestHexuTag?: string;
  latestUiTag?: string;
  currentTag: string | undefined;
  hexuVersion: string;
  hasPaseo: boolean;
  selfSha256: string | undefined;
  remoteHexuSha256: string | undefined;
  installedUi: InstalledUi | undefined;
  remoteUiSha256: string | undefined;
  uiSupported: boolean;
  only: UpdateTarget | undefined;
}): UpdateCheckReport {
  const latestUiTag = input.latestUiTag ?? input.latestTag;
  const checkHexu = input.only === undefined || input.only === "hexu";
  const checkPaseo = input.only === undefined || input.only === "hexud";
  const checkUi = input.only === undefined || input.only === "hexu-ui";

  const hexuUpdate =
    checkHexu &&
    input.latestHexuTag !== undefined &&
    newerHexuRelease(input.latestHexuTag, input.hexuVersion) &&
    input.remoteHexuSha256 !== undefined &&
    input.selfSha256 !== undefined &&
    input.remoteHexuSha256 !== input.selfSha256;

  const paseoUpdate = checkPaseo && (!input.hasPaseo || input.currentTag !== input.latestTag);

  let uiUpdate = false;
  if (checkUi && input.uiSupported && input.remoteUiSha256 !== undefined) {
    if (input.installedUi === undefined) {
      // On Linux/Windows x64, `hexu install`/`hexu update` includes hexu-ui when installing Paseo.
      // When `--only hexu-ui` / `--only ui` is requested explicitly, an absent hexu-ui is also installable.
      uiUpdate = input.only === "hexu-ui" || !input.hasPaseo;
    } else if (input.installedUi.tag !== undefined && isNewerTag(input.installedUi.tag, latestUiTag)) {
      // Never offer a downgrade when a fallback tag is older than an already-installed hexu-ui-v* build.
      uiUpdate = false;
    } else if (input.installedUi.sha256 !== undefined) {
      uiUpdate = input.installedUi.sha256 !== input.remoteUiSha256;
    } else {
      uiUpdate = input.installedUi.tag !== latestUiTag;
    }
  }

  return {
    tag: input.latestTag,
    hexu_tag: input.latestHexuTag ?? null,
    hexu_ui_tag: checkUi ? latestUiTag : null,
    current_tag: input.currentTag ?? null,
    current_hexu_ui_tag: input.installedUi?.tag ?? null,
    hexu_version: input.hexuVersion,
    hexu_update_available: hexuUpdate,
    paseo_update_available: paseoUpdate,
    hexu_ui_update_available: uiUpdate,
    update_available: hexuUpdate || paseoUpdate || uiUpdate,
    only: input.only ?? null,
  };
}

export function formatUpdateCheckText(report: UpdateCheckReport): string {
  const lines: string[] = [];
  if (report.only === "hexu") {
    lines.push(`latest hexu release: ${report.hexu_tag ?? "unavailable"}`);
  } else if (report.only === "hexu-ui") {
    lines.push(`latest hexu-ui release: ${report.hexu_ui_tag}`);
  } else if (report.only === null && report.hexu_ui_tag !== report.tag) {
    lines.push(`latest release: ${report.tag} (hexu-ui: ${report.hexu_ui_tag})`);
  } else {
    lines.push(`latest release: ${report.tag}`);
  }
  const state = (available: boolean, current: string, targetTag: string) =>
    available ? `update available (${current} -> ${targetTag})` : `up to date (${current})`;
  if (report.only === null || report.only === "hexu") {
    const status = report.hexu_tag === null
      ? `${report.hexu_version} (no standalone release found)`
      : state(report.hexu_update_available, report.hexu_version, report.hexu_tag);
    lines.push(`hexu: ${status}`);
  }
  if (report.only === null || report.only === "hexud") {
    lines.push(`hexud: ${state(report.paseo_update_available, report.current_tag ?? "not installed", report.tag)}`);
  }
  if (report.only === null || report.only === "hexu-ui") {
    const currentUi = report.current_hexu_ui_tag;
    if (report.hexu_ui_update_available) {
      lines.push(
        `hexu-ui: update available (${currentUi !== null ? `${currentUi} -> ${report.hexu_ui_tag}` : `-> ${report.hexu_ui_tag}`})`,
      );
    } else {
      lines.push(`hexu-ui: ${currentUi !== null ? `up to date (${currentUi})` : "up to date"}`);
    }
  }
  return lines.join("\n");
}
