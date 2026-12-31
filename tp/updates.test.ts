import { afterEach, describe, expect, test } from "bun:test";
import { chmodSync, linkSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  buildUpdateCheckReport,
  compareReleaseTags,
  detectInstalledUi,
  findMacDmgBundle,
  formatUpdateCheckText,
  isNewerTag,
  legacyMacAppPath,
  macAppTarget,
  newerTpRelease,
  normalizeUpdateTarget,
  replaceTp,
  resolveReleaseTags,
  selectLatestDaemonRelease,
  selectLatestUiRelease,
  sha256Bytes,
  uiAssetSpec,
  windowsShimText,
  windowsUiShimTarget,
} from "./updates.ts";
import type { GitHubRelease } from "./updates.ts";
import { parse, schema } from "./cli.ts";

const tempRoots: string[] = [];

afterEach(() => {
  while (tempRoots.length > 0) {
    rmSync(tempRoots.pop()!, { recursive: true, force: true });
  }
});

function makeRoot(): string {
  const dir = mkdtempSync(join(tmpdir(), "tp-updates-test-"));
  tempRoots.push(dir);
  return dir;
}

describe("uiAssetSpec", () => {
  test("selects raw binary or AppImage on Linux x64, exe on Windows x64, and dmg on macOS", () => {
    expect(uiAssetSpec("linux-x64", false)).toEqual({
      asset: "tpui-linux-x64",
      storedName: "tpui",
      isAppImage: false,
      isMacDmg: false,
      isWindowsExe: false,
    });
    expect(uiAssetSpec("linux-x64", true)).toEqual({
      asset: "tpui-linux-x64.AppImage",
      storedName: "tpui.AppImage",
      isAppImage: true,
      isMacDmg: false,
      isWindowsExe: false,
    });
    expect(uiAssetSpec("windows-x64", false)).toEqual({
      asset: "tpui-windows-x64.exe",
      storedName: "tpui.exe",
      isAppImage: false,
      isMacDmg: false,
      isWindowsExe: true,
    });
    expect(uiAssetSpec("darwin-arm64", false)).toEqual({
      asset: "tpui-macos.dmg",
      storedName: "TurboPaseo.app",
      isAppImage: false,
      isMacDmg: true,
      isWindowsExe: false,
    });
    expect(uiAssetSpec("darwin-x64", false)?.asset).toBe("tpui-macos.dmg");
    expect(uiAssetSpec("darwin-x64", false)?.storedName).toBe("TurboPaseo.app");
    expect(uiAssetSpec("linux-arm64", false)).toBeUndefined();
  });
});

describe("detectInstalledUi", () => {
  test("detects tp-managed binary, tp-managed AppImage, and standalone AppImage on Linux x64", () => {
    const root = makeRoot();
    const prefix = join(root, ".local");
    const rel = "paseo-0.23.0-porffor-linux-x64";
    const relDir = join(prefix, "opt", "turbopaseo", rel);
    const binDir = join(prefix, "bin");
    mkdirSync(relDir, { recursive: true });
    mkdirSync(binDir, { recursive: true });

    // 1. Standalone AppImage in bin/
    const standaloneImg = join(binDir, "tpui.AppImage");
    writeFileSync(standaloneImg, "appimage-v1");
    const standalone = detectInstalledUi({
      host: "linux-x64",
      prefix,
      homeDir: root,
      currentRelease: rel,
      currentTag: "v0.23.0-tp-8",
    });
    expect(standalone?.kind).toBe("standalone-appimage");
    expect(standalone?.path).toBe(standaloneImg);
    expect(standalone?.asset).toBe("tpui-linux-x64.AppImage");
    expect(standalone?.sha256).toBe(sha256Bytes(new TextEncoder().encode("appimage-v1")));

    // 2. tp-managed binary inside release dir
    const managedBin = join(relDir, "tpui");
    writeFileSync(managedBin, "elf-v1");
    const binFound = detectInstalledUi({
      host: "linux-x64",
      prefix,
      homeDir: root,
      currentRelease: rel,
      currentTag: "v0.23.0-tp-8",
    });
    expect(binFound?.kind).toBe("tp-binary");
    expect(binFound?.asset).toBe("tpui-linux-x64");

    // 3. tp-managed AppImage inside release dir takes precedence
    const managedImg = join(relDir, "tpui.AppImage");
    writeFileSync(managedImg, "appimage-v2");
    const imgFound = detectInstalledUi({
      host: "linux-x64",
      prefix,
      homeDir: root,
      currentRelease: rel,
      currentTag: "v0.23.0-tp-8",
    });
    expect(imgFound?.kind).toBe("tp-appimage");
    expect(imgFound?.asset).toBe("tpui-linux-x64.AppImage");

    // 4. Symlink bin/tpui -> standalone AppImage outside opt/turbopaseo
    rmSync(relDir, { recursive: true, force: true });
    rmSync(standaloneImg);
    const customImg = join(root, "Downloads", "tpui-linux-x64.AppImage");
    mkdirSync(join(root, "Downloads"), { recursive: true });
    writeFileSync(customImg, "custom-appimage");
    symlinkSync(customImg, join(binDir, "tpui"));
    const linked = detectInstalledUi({
      host: "linux-x64",
      prefix,
      homeDir: root,
    });
    expect(linked?.kind).toBe("standalone-appimage");
    expect(linked?.path).toBe(customImg);
  });

  test("detects Windows tpui.exe and validates managed tpui.cmd shims", () => {
    const root = makeRoot();
    const prefix = join(root, ".local");
    const opt = join(prefix, "opt", "turbopaseo");
    const rel = "paseo-0.23.0-porffor-windows-x64";
    const relDir = join(opt, rel);
    const binDir = join(prefix, "bin");
    mkdirSync(relDir, { recursive: true });
    mkdirSync(binDir, { recursive: true });
    const exe = join(relDir, "tpui.exe");
    writeFileSync(exe, "mz-exe");

    const found = detectInstalledUi({
      host: "windows-x64",
      prefix,
      homeDir: root,
      currentRelease: rel,
      currentTag: "v0.23.0-tp-8",
    });
    expect(found?.kind).toBe("tp-windows");
    expect(found?.path).toBe(exe);
    expect(found?.asset).toBe("tpui-windows-x64.exe");

    const shim = join(binDir, "tpui.cmd");
    expect(windowsUiShimTarget(shim, opt)).toBeUndefined();
    writeFileSync(shim, windowsShimText(exe));
    expect(windowsUiShimTarget(shim, opt)).toBe(exe);
    writeFileSync(shim, "@echo off\r\nC:\\Other\\tpui.exe %*\r\n");
    expect(windowsUiShimTarget(shim, opt)).toBe("");
  });

  test("detects macOS TurboPaseo.app, migrates legacy TPUI.app, and resolves /Applications or ~/Applications", () => {
    const root = makeRoot();
    const prefix = join(root, ".local");
    const opt = join(prefix, "opt", "turbopaseo");
    const systemApps = join(root, "SystemApplications");
    const userApps = join(root, "Applications");
    const legacyBundle = join(systemApps, "TPUI.app");
    mkdirSync(opt, { recursive: true });
    mkdirSync(legacyBundle, { recursive: true });
    writeFileSync(
      join(opt, "tpui-macos.json"),
      JSON.stringify({ tag: "v0.23.0-tp-8", sha256: "abc123", path: legacyBundle }),
    );

    const legacyFound = detectInstalledUi({
      host: "darwin-arm64",
      prefix,
      homeDir: root,
      macApplicationsDirs: [systemApps, userApps],
    });
    expect(legacyFound).toEqual({
      kind: "macos-app",
      path: legacyBundle,
      asset: "tpui-macos.dmg",
      tag: "v0.23.0-tp-8",
      sha256: "abc123",
    });
    const migratedTarget = macAppTarget(root, legacyFound, systemApps);
    expect(migratedTarget).toBe(join(systemApps, "TurboPaseo.app"));
    expect(legacyMacAppPath(migratedTarget, legacyFound)).toBe(legacyBundle);

    // Existing ~/Applications/TPUI.app migrates inside ~/Applications.
    const userLegacy = join(userApps, "TPUI.app");
    expect(
      macAppTarget(
        root,
        { kind: "macos-app", path: userLegacy, asset: "tpui-macos.dmg" },
        systemApps,
      ),
    ).toBe(join(userApps, "TurboPaseo.app"));

    // Once TurboPaseo.app exists beside a stale TPUI.app record, detection prefers TurboPaseo.app.
    const newBundle = join(systemApps, "TurboPaseo.app");
    mkdirSync(newBundle, { recursive: true });
    const preferred = detectInstalledUi({
      host: "darwin-arm64",
      prefix,
      homeDir: root,
      macApplicationsDirs: [systemApps, userApps],
    });
    expect(preferred?.path).toBe(newBundle);
    expect(macAppTarget(root, preferred, systemApps)).toBe(newBundle);
    expect(legacyMacAppPath(newBundle, preferred)).toBe(legacyBundle);

    // Fresh install uses writable /Applications and falls back to ~/Applications when unavailable.
    expect(macAppTarget(root, undefined, systemApps)).toBe(join(systemApps, "TurboPaseo.app"));
    expect(macAppTarget(root, undefined, join(root, "missing-apps"))).toBe(
      join(root, "Applications", "TurboPaseo.app"),
    );

    const readOnlyApps = join(root, "ReadOnlyApps");
    mkdirSync(readOnlyApps, { recursive: true });
    chmodSync(readOnlyApps, 0o555);
    try {
      if (process.getuid?.() !== 0) {
        expect(macAppTarget(root, undefined, readOnlyApps)).toBe(
          join(root, "Applications", "TurboPaseo.app"),
        );
      }
    } finally {
      chmodSync(readOnlyApps, 0o755);
    }

    // DMG bundle lookup accepts both TurboPaseo.app and legacy TPUI.app.
    const dmgNew = join(root, "dmg-new");
    const dmgOld = join(root, "dmg-old");
    const dmgEmpty = join(root, "dmg-empty");
    mkdirSync(join(dmgNew, "TurboPaseo.app"), { recursive: true });
    mkdirSync(join(dmgOld, "TPUI.app"), { recursive: true });
    mkdirSync(dmgEmpty, { recursive: true });
    expect(findMacDmgBundle(dmgNew)).toBe(join(dmgNew, "TurboPaseo.app"));
    expect(findMacDmgBundle(dmgOld)).toBe(join(dmgOld, "TPUI.app"));
    expect(findMacDmgBundle(dmgEmpty)).toBeUndefined();
  });
});

describe("standalone CLI releases", () => {
  test("orders versions and rebuilds numerically and keeps host assets on their own tracks", () => {
    expect(isNewerTag("tp-v1.0.0", "v0.23.0-tp-12")).toBe(true);
    expect(isNewerTag("tp-v1.0.0", "v9.0.0-tp-12")).toBe(true);
    expect(isNewerTag("tp-v1.0.1", "tp-v1.0.0")).toBe(true);
    expect(isNewerTag("tp-v1.0.0-10", "tp-v1.0.0-2")).toBe(true);
    expect(newerTpRelease("tp-v1.0.0", "1.0.0")).toBe(false);
    expect(newerTpRelease("tp-v1.0.0-1", "1.0.0")).toBe(true);
    expect(newerTpRelease("tp-v1.0.0", "tp-v1.0.1")).toBe(false);
    expect(newerTpRelease("v9.1.0-tp-1", "tp-v1.0.0")).toBe(false);

    const tpAsset = "tp-linux-x64";
    const uiAsset = "tpui-linux-x64";
    const daemonAssets = ["paseo-tp-linux-x64", tpAsset];
    const assets = [...daemonAssets, uiAsset].map((name) => ({ name }));
    const releases = [
      { tag_name: "tp-v1.0.2", assets, draft: true },
      { tag_name: "tp-v1.0.3", assets, prerelease: true },
      { tag_name: "tp-v1.0.4-0", assets },
      { tag_name: "tp-v1.0.5", assets: [{ name: "tp-darwin-x64" }] },
      { tag_name: "tp-v1.0.1", assets },
      { tag_name: "tpui-v1.0.0", assets },
      { tag_name: "tp-v1.0.0", assets },
      { tag_name: "v0.23.2-tp-1", assets },
    ];
    expect(resolveReleaseTags({ releases, tpAsset, uiAsset, daemonAssets })).toEqual({
      tpTag: "tp-v1.0.1", uiTag: "tpui-v1.0.0", daemonTag: "v0.23.2-tp-1",
    });
    expect(resolveReleaseTags({ fallbackLatest: "tp-v1.0.0", daemonAssets }).daemonTag).toBeUndefined();
  });

  test("component shortcuts work with --check and reject conflicting selections", () => {
    for (const target of ["tp", "ui", "daemon"]) {
      const flag = "--only-" + target;
      expect(parse(["update", "--check", flag]).args.only).toBe(target);
      expect(JSON.stringify(schema(["update"]))).toContain(flag);
    }
    expect(() => parse(["update", "--only-tp", "--only-daemon"])).toThrow("only one");
    expect(() => parse(["upgrade", "--only-tp", "--only", "ui"])).toThrow("only one");
  });

  test("checks the selected CLI release and refuses a downgrade despite different checksums", () => {
    const input = {
      latestTag: "v0.23.2-tp-1", latestTpTag: "tp-v1.0.1", latestUiTag: "tpui-v1.0.2",
      currentTag: undefined, tpVersion: "tp-v1.0.0", hasPaseo: false,
      selfSha256: "old", remoteTpSha256: "new", installedUi: undefined, remoteUiSha256: "new-ui",
      uiSupported: true, only: normalizeUpdateTarget(parse(["update", "--only-tp"]).args.only),
    };
    const report = buildUpdateCheckReport(input);
    expect(report.tp_tag).toBe(input.latestTpTag);
    expect(report.tp_update_available).toBe(true);
    expect(report.paseo_update_available).toBe(false);
    expect(report.tpui_update_available).toBe(false);
    expect(formatUpdateCheckText(report)).toContain("tp-v1.0.0 -> tp-v1.0.1");
    expect(buildUpdateCheckReport({ ...input, only: undefined }).tp_update_available).toBe(true);
    expect(buildUpdateCheckReport({ ...input, tpVersion: "tp-v1.0.2" }).update_available).toBe(false);
    expect(buildUpdateCheckReport({ ...input, latestTpTag: undefined }).update_available).toBe(false);
  });

  test.skipIf(process.platform === "win32")("self-update verifies the checksum and version before an atomic rename", () => {
    const dir = makeRoot();
    const self = join(dir, "tp");
    const old = join(dir, "original");
    writeFileSync(self, "old");
    linkSync(self, old);
    const tag = "tp-v1.0.1";
    const good = Buffer.from('#!/bin/sh\n[ "$1" = --version ] || exit 2\necho tp-v1.0.1\n');
    const bad = Buffer.from("#!/bin/sh\nexit 1\n");
    expect(() => replaceTp(self, good, "wrong", tag)).toThrow("checksum");
    expect(() => replaceTp(self, bad, sha256Bytes(bad), tag)).toThrow("version");
    expect(() => replaceTp(self, good, sha256Bytes(good), "tp-v1.0.2")).toThrow("version");
    expect(readFileSync(self, "utf8")).toBe("old");
    expect(readdirSync(dir).sort()).toEqual(["original", "tp"]);
    replaceTp(self, good, sha256Bytes(good), tag);
    expect(readFileSync(self)).toEqual(good);
    expect(readFileSync(old, "utf8")).toBe("old");
    expect(readdirSync(dir).sort()).toEqual(["original", "tp"]);
  });
});

describe("buildUpdateCheckReport and CLI parsing", () => {
  test("computes per-component availability and respects --only filters", () => {
    const full = buildUpdateCheckReport({
      latestTpTag: "tp-v1.0.0",
      latestTag: "v0.23.0-tp-9",
      currentTag: "v0.23.0-tp-8",
      tpVersion: "v0.23.0-tp-8",
      hasPaseo: true,
      selfSha256: "aaa",
      remoteTpSha256: "bbb",
      installedUi: {
        kind: "tp-binary",
        path: "/opt/tpui",
        asset: "tpui-linux-x64",
        tag: "v0.23.0-tp-8",
        sha256: "111",
      },
      remoteUiSha256: "222",
      uiSupported: true,
      only: undefined,
    });
    expect(full.tp_update_available).toBe(true);
    expect(full.paseo_update_available).toBe(true);
    expect(full.tpui_update_available).toBe(true);
    expect(full.update_available).toBe(true);
    expect(formatUpdateCheckText(full)).toContain("latest release: v0.23.0-tp-9");

    const onlyTpui = buildUpdateCheckReport({
      latestTag: "v0.23.0-tp-9",
      currentTag: "v0.23.0-tp-8",
      tpVersion: "v0.23.0-tp-8",
      hasPaseo: true,
      selfSha256: "aaa",
      remoteTpSha256: "bbb",
      installedUi: {
        kind: "tp-binary",
        path: "/opt/tpui",
        asset: "tpui-linux-x64",
        tag: "v0.23.0-tp-9",
        sha256: "222",
      },
      remoteUiSha256: "222",
      uiSupported: true,
      only: "tpui",
    });
    expect(onlyTpui.tp_update_available).toBe(false);
    expect(onlyTpui.paseo_update_available).toBe(false);
    expect(onlyTpui.tpui_update_available).toBe(false);
    expect(onlyTpui.update_available).toBe(false);
  });

  test("parses update --check, --only (including ui and daemon aliases), and --appimage flags", () => {
    const check = parse(["update", "--check", "--json"]);
    expect(check.command).toBe("update");
    expect(check.args.check).toBe("true");

    const only = parse(["update", "--only", "tpui", "--appimage"]);
    expect(only.args.only).toBe("tpui");
    expect(only.args.appimage).toBe("true");

    const onlyUi = parse(["update", "--only", "ui"]);
    expect(onlyUi.args.only).toBe("ui");
    expect(normalizeUpdateTarget(onlyUi.args.only)).toBe("tpui");

    const onlyDaemon = parse(["update", "--only", "daemon"]);
    expect(onlyDaemon.args.only).toBe("daemon");
    expect(normalizeUpdateTarget(onlyDaemon.args.only)).toBe("paseo-tp");
    expect(normalizeUpdateTarget("tp")).toBe("tp");
    expect(normalizeUpdateTarget(undefined)).toBeUndefined();

    const installImg = parse(["install", "--appimage"]);
    expect(installImg.command).toBe("install");
    expect(installImg.args.appimage).toBe("true");
  });

  test("resolves decoupled tpui-v* and v*-tp-* releases independently with make_latest: false fallback", () => {
    expect(isNewerTag("tpui-v1.0.0", "v0.23.0-tp-12")).toBe(true);
    expect(isNewerTag("tpui-v1.0.1", "tpui-v1.0.0")).toBe(true);
    expect(isNewerTag("v0.23.0-tp-12", "tpui-v1.0.0")).toBe(false);
    expect(isNewerTag("v1.0.0-tp-1", "tpui-v1.0.0")).toBe(false);
    expect(compareReleaseTags("tpui-v1.0.0", "tpui-v1.0.0")).toBe(0);

    const mixed: GitHubRelease[] = [
      {
        tag_name: "tpui-v1.0.2",
        draft: true,
        prerelease: false,
        assets: [{ name: "tpui-linux-x64" }],
      },
      {
        tag_name: "tpui-v1.0.2-rc1",
        draft: false,
        prerelease: true,
        assets: [{ name: "tpui-linux-x64" }],
      },
      {
        tag_name: "tpui-v1.0.1",
        draft: false,
        prerelease: false,
        assets: [{ name: "tpui-linux-x64" }, { name: "tpui-windows-x64.exe" }],
      },
      {
        tag_name: "tpui-v1.0.0",
        draft: false,
        prerelease: false,
        assets: [{ name: "tpui-linux-x64" }, { name: "tpui-macos.dmg" }],
      },
      {
        tag_name: "v0.23.0-tp-12",
        draft: false,
        prerelease: false,
        assets: [
          { name: "tp-linux-x64" },
          { name: "paseo-tp-linux-x64" },
          { name: "tpui-linux-x64" },
          { name: "tpui-macos.dmg" },
        ],
      },
    ];

    expect(selectLatestUiRelease(mixed, "tpui-linux-x64")).toBe("tpui-v1.0.1");
    expect(selectLatestUiRelease(mixed, "tpui-macos.dmg")).toBe("tpui-v1.0.0");
    expect(selectLatestDaemonRelease(mixed, ["paseo-tp-linux-x64", "tp-linux-x64"])).toBe("v0.23.0-tp-12");

    // Combined resolution with /releases/latest staying on v0.23.0-tp-12 (make_latest: false on tpui-v*).
    expect(
      resolveReleaseTags({
        releases: mixed,
        fallbackLatest: "v0.23.0-tp-12",
        uiAsset: "tpui-linux-x64",
        daemonAssets: ["paseo-tp-linux-x64", "tp-linux-x64"],
      }),
    ).toEqual({
      daemonTag: "v0.23.0-tp-12",
      uiTag: "tpui-v1.0.1",
    });

    // API unavailable: falls back cleanly to /releases/latest for both daemon and UI.
    expect(
      resolveReleaseTags({
        releases: undefined,
        fallbackLatest: "v0.23.0-tp-12",
        uiAsset: "tpui-linux-x64",
        daemonAssets: ["paseo-tp-linux-x64", "tp-linux-x64"],
      }),
    ).toEqual({
      daemonTag: "v0.23.0-tp-12",
      uiTag: "v0.23.0-tp-12",
    });

    // /releases/latest pointing at a tpui-v* tag still resolves the daemon from the releases list.
    expect(
      resolveReleaseTags({
        releases: mixed,
        fallbackLatest: "tpui-v1.0.1",
        daemonAssets: ["paseo-tp-linux-x64"],
      }),
    ).toEqual({
      daemonTag: "v0.23.0-tp-12",
      uiTag: "v0.23.0-tp-12",
    });
  });

  test("reports separate daemon and TPUI versions and avoids downgrading newer tpui-v* on fallback", () => {
    const decoupled = buildUpdateCheckReport({
      latestTag: "v0.23.0-tp-12",
      latestUiTag: "tpui-v1.0.0",
      currentTag: "v0.23.0-tp-12",
      tpVersion: "v0.23.0-tp-12",
      hasPaseo: true,
      selfSha256: "aaa",
      remoteTpSha256: "aaa",
      installedUi: {
        kind: "tp-binary",
        path: "/opt/tpui",
        asset: "tpui-linux-x64",
        tag: "v0.23.0-tp-12",
        sha256: "old-ui",
      },
      remoteUiSha256: "new-ui",
      uiSupported: true,
      only: undefined,
    });
    expect(decoupled.tag).toBe("v0.23.0-tp-12");
    expect(decoupled.tpui_tag).toBe("tpui-v1.0.0");
    expect(decoupled.current_tpui_tag).toBe("v0.23.0-tp-12");
    expect(decoupled.paseo_update_available).toBe(false);
    expect(decoupled.tp_update_available).toBe(false);
    expect(decoupled.tpui_update_available).toBe(true);
    expect(decoupled.update_available).toBe(true);
    const text = formatUpdateCheckText(decoupled);
    expect(text).toContain("latest release: v0.23.0-tp-12 (tpui: tpui-v1.0.0)");
    expect(text).toContain("tpui: update available (v0.23.0-tp-12 -> tpui-v1.0.0)");

    // `--only ui` displays only the TPUI release tag.
    const uiOnly = buildUpdateCheckReport({
      latestTag: "v0.23.0-tp-12",
      latestUiTag: "tpui-v1.0.1",
      currentTag: "v0.23.0-tp-12",
      tpVersion: "v0.23.0-tp-12",
      hasPaseo: true,
      selfSha256: "aaa",
      remoteTpSha256: "bbb",
      installedUi: {
        kind: "tp-binary",
        path: "/opt/tpui",
        asset: "tpui-linux-x64",
        tag: "tpui-v1.0.0",
        sha256: "v100",
      },
      remoteUiSha256: "v101",
      uiSupported: true,
      only: normalizeUpdateTarget("ui"),
    });
    expect(uiOnly.tpui_update_available).toBe(true);
    expect(uiOnly.paseo_update_available).toBe(false);
    expect(formatUpdateCheckText(uiOnly)).toContain("latest tpui release: tpui-v1.0.1");
    expect(formatUpdateCheckText(uiOnly)).toContain("tpui: update available (tpui-v1.0.0 -> tpui-v1.0.1)");

    // `--only daemon` ignores TPUI updates.
    const daemonOnly = buildUpdateCheckReport({
      latestTag: "v0.23.0-tp-12",
      latestUiTag: "tpui-v1.0.1",
      currentTag: "v0.23.0-tp-12",
      tpVersion: "v0.23.0-tp-12",
      hasPaseo: true,
      selfSha256: "aaa",
      remoteTpSha256: "aaa",
      installedUi: {
        kind: "tp-binary",
        path: "/opt/tpui",
        asset: "tpui-linux-x64",
        tag: "v0.23.0-tp-12",
        sha256: "old",
      },
      remoteUiSha256: "new",
      uiSupported: true,
      only: normalizeUpdateTarget("daemon"),
    });
    expect(daemonOnly.paseo_update_available).toBe(false);
    expect(daemonOnly.tpui_update_available).toBe(false);
    expect(daemonOnly.update_available).toBe(false);

    // Installed tpui-v1.0.0 must not be downgraded when API fallback returns older v0.23.0-tp-12.
    const fallbackNoDowngrade = buildUpdateCheckReport({
      latestTag: "v0.23.0-tp-12",
      latestUiTag: "v0.23.0-tp-12",
      currentTag: "v0.23.0-tp-12",
      tpVersion: "v0.23.0-tp-12",
      hasPaseo: true,
      selfSha256: "aaa",
      remoteTpSha256: "aaa",
      installedUi: {
        kind: "tp-binary",
        path: "/opt/tpui",
        asset: "tpui-linux-x64",
        tag: "tpui-v1.0.0",
        sha256: "v100",
      },
      remoteUiSha256: "old-v023",
      uiSupported: true,
      only: undefined,
    });
    expect(fallbackNoDowngrade.tpui_update_available).toBe(false);
    expect(fallbackNoDowngrade.update_available).toBe(false);
  });
});
