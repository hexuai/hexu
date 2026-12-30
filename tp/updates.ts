// Pure, cross-platform update planning and helper functions for `tp install` and `tp update`.
// Kept self-contained for both Porffor static compilation and `bun test tp/`.
import { createHash } from "node:crypto";
import { existsSync, lstatSync, mkdirSync, readFileSync, readlinkSync, rmSync, statSync } from "node:fs";
import { basename, dirname, join } from "node:path";

export const MAC_APP_NAME = "TurboPaseo.app";
export const LEGACY_MAC_APP_NAME = "TPUI.app";
export const MAC_APP_EXECUTABLE = "TPUI";

export type UpdateTarget = "tp" | "paseo-tp" | "tpui";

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
  current_tag: string | null;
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
  const checkTp = input.only === undefined || input.only === "tp";
  const checkPaseo = input.only === undefined || input.only === "paseo-tp";
  const checkUi = input.only === undefined || input.only === "tpui";

  const tpUpdate =
    checkTp &&
    input.remoteTpSha256 !== undefined &&
    input.selfSha256 !== undefined &&
    input.remoteTpSha256 !== input.selfSha256;

  const paseoUpdate = checkPaseo && (!input.hasPaseo || input.currentTag !== input.latestTag);

  let uiUpdate = false;
  if (checkUi && input.uiSupported && input.remoteUiSha256 !== undefined) {
    if (input.installedUi === undefined) {
      // On Linux/Windows x64, `tp install`/`tp update` includes tpui when installing Paseo.
      // When `--only tpui` is requested explicitly, an absent tpui is also installable.
      uiUpdate = input.only === "tpui" || !input.hasPaseo;
    } else if (input.installedUi.sha256 !== undefined) {
      uiUpdate = input.installedUi.sha256 !== input.remoteUiSha256;
    } else {
      uiUpdate = input.installedUi.tag !== input.latestTag;
    }
  }

  return {
    tag: input.latestTag,
    current_tag: input.currentTag ?? null,
    tp_version: input.tpVersion,
    tp_update_available: tpUpdate,
    paseo_update_available: paseoUpdate,
    tpui_update_available: uiUpdate,
    update_available: tpUpdate || paseoUpdate || uiUpdate,
    only: input.only ?? null,
  };
}

export function formatUpdateCheckText(report: UpdateCheckReport): string {
  const lines: string[] = [`latest release: ${report.tag}`];
  const state = (available: boolean, current: string) =>
    available ? `update available (${current} -> ${report.tag})` : `up to date (${current})`;
  if (report.only === null || report.only === "tp") {
    lines.push(`tp: ${state(report.tp_update_available, report.tp_version)}`);
  }
  if (report.only === null || report.only === "paseo-tp") {
    lines.push(`paseo-tp: ${state(report.paseo_update_available, report.current_tag ?? "not installed")}`);
  }
  if (report.only === null || report.only === "tpui") {
    lines.push(`tpui: ${report.tpui_update_available ? `update available (-> ${report.tag})` : "up to date"}`);
  }
  return lines.join("\n");
}
