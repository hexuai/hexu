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
  newerHexuRelease,
  normalizeUpdateTarget,
  replaceHexu,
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
  const dir = mkdtempSync(join(tmpdir(), "hexu-updates-test-"));
  tempRoots.push(dir);
  return dir;
}

describe("uiAssetSpec", () => {
  test("selects raw binary or AppImage on Linux x64, exe on Windows x64, and dmg on macOS", () => {
    expect(uiAssetSpec("linux-x64", false)).toEqual({
      asset: "hexu-ui-linux-x64",
      storedName: "hexu-ui",
      isAppImage: false,
      isMacDmg: false,
      isWindowsExe: false,
    });
    expect(uiAssetSpec("linux-x64", true)).toEqual({
      asset: "hexu-ui-linux-x64.AppImage",
      storedName: "hexu-ui.AppImage",
      isAppImage: true,
      isMacDmg: false,
      isWindowsExe: false,
    });
    expect(uiAssetSpec("windows-x64", false)).toEqual({
      asset: "hexu-ui-windows-x64.exe",
      storedName: "hexu-ui.exe",
      isAppImage: false,
      isMacDmg: false,
      isWindowsExe: true,
    });
    expect(uiAssetSpec("darwin-arm64", false)).toEqual({
      asset: "hexu-ui-macos.dmg",
      storedName: "hexu.app",
      isAppImage: false,
      isMacDmg: true,
      isWindowsExe: false,
    });
    expect(uiAssetSpec("darwin-x64", false)?.asset).toBe("hexu-ui-macos.dmg");
    expect(uiAssetSpec("darwin-x64", false)?.storedName).toBe("hexu.app");
    expect(uiAssetSpec("linux-arm64", false)).toBeUndefined();
  });
});

describe("detectInstalledUi", () => {
  test("detects hexu-managed binary, hexu-managed AppImage, and standalone AppImage on Linux x64", () => {
    const root = makeRoot();
    const prefix = join(root, ".local");
    const rel = "paseo-0.23.0-porffor-linux-x64";
    const relDir = join(prefix, "opt", "hexu", rel);
    const binDir = join(prefix, "bin");
    mkdirSync(relDir, { recursive: true });
    mkdirSync(binDir, { recursive: true });

    // 1. Standalone AppImage in bin/
    const standaloneImg = join(binDir, "hexu-ui.AppImage");
    writeFileSync(standaloneImg, "appimage-v1");
    const standalone = detectInstalledUi({
      host: "linux-x64",
      prefix,
      homeDir: root,
      currentRelease: rel,
      currentTag: "v0.23.0-hexu-8",
    });
    expect(standalone?.kind).toBe("standalone-appimage");
    expect(standalone?.path).toBe(standaloneImg);
    expect(standalone?.asset).toBe("hexu-ui-linux-x64.AppImage");
    expect(standalone?.sha256).toBe(sha256Bytes(new TextEncoder().encode("appimage-v1")));

    // 2. hexu-managed binary inside release dir
    const managedBin = join(relDir, "hexu-ui");
    writeFileSync(managedBin, "elf-v1");
    const binFound = detectInstalledUi({
      host: "linux-x64",
      prefix,
      homeDir: root,
      currentRelease: rel,
      currentTag: "v0.23.0-hexu-8",
    });
    expect(binFound?.kind).toBe("hexu-binary");
    expect(binFound?.asset).toBe("hexu-ui-linux-x64");

    // 3. hexu-managed AppImage inside release dir takes precedence
    const managedImg = join(relDir, "hexu-ui.AppImage");
    writeFileSync(managedImg, "appimage-v2");
    const imgFound = detectInstalledUi({
      host: "linux-x64",
      prefix,
      homeDir: root,
      currentRelease: rel,
      currentTag: "v0.23.0-hexu-8",
    });
    expect(imgFound?.kind).toBe("hexu-appimage");
    expect(imgFound?.asset).toBe("hexu-ui-linux-x64.AppImage");

    // 4. Symlink bin/hexu-ui -> standalone AppImage outside opt/hexu
    rmSync(relDir, { recursive: true, force: true });
    rmSync(standaloneImg);
    const customImg = join(root, "Downloads", "hexu-ui-linux-x64.AppImage");
    mkdirSync(join(root, "Downloads"), { recursive: true });
    writeFileSync(customImg, "custom-appimage");
    symlinkSync(customImg, join(binDir, "hexu-ui"));
    const linked = detectInstalledUi({
      host: "linux-x64",
      prefix,
      homeDir: root,
    });
    expect(linked?.kind).toBe("standalone-appimage");
    expect(linked?.path).toBe(customImg);
  });

  test("detects Windows hexu-ui.exe and validates managed hexu-ui.cmd shims", () => {
    const root = makeRoot();
    const prefix = join(root, ".local");
    const opt = join(prefix, "opt", "hexu");
    const rel = "paseo-0.23.0-porffor-windows-x64";
    const relDir = join(opt, rel);
    const binDir = join(prefix, "bin");
    mkdirSync(relDir, { recursive: true });
    mkdirSync(binDir, { recursive: true });
    const exe = join(relDir, "hexu-ui.exe");
    writeFileSync(exe, "mz-exe");

    const found = detectInstalledUi({
      host: "windows-x64",
      prefix,
      homeDir: root,
      currentRelease: rel,
      currentTag: "v0.23.0-hexu-8",
    });
    expect(found?.kind).toBe("hexu-windows");
    expect(found?.path).toBe(exe);
    expect(found?.asset).toBe("hexu-ui-windows-x64.exe");

    const shim = join(binDir, "hexu-ui.cmd");
    expect(windowsUiShimTarget(shim, opt)).toBeUndefined();
    writeFileSync(shim, windowsShimText(exe));
    expect(windowsUiShimTarget(shim, opt)).toBe(exe);
    writeFileSync(shim, "@echo off\r\nC:\\Other\\hexu-ui.exe %*\r\n");
    expect(windowsUiShimTarget(shim, opt)).toBe("");
  });

  test("detects macOS hexu.app, migrates legacy hexu.app, and resolves /Applications or ~/Applications", () => {
    const root = makeRoot();
    const prefix = join(root, ".local");
    const opt = join(prefix, "opt", "hexu");
    const systemApps = join(root, "SystemApplications");
    const userApps = join(root, "Applications");
    const legacyBundle = join(systemApps, "hexu.app");
    mkdirSync(opt, { recursive: true });
    mkdirSync(legacyBundle, { recursive: true });
    writeFileSync(
      join(opt, "hexu-ui-macos.json"),
      JSON.stringify({ tag: "v0.23.0-hexu-8", sha256: "abc123", path: legacyBundle }),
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
      asset: "hexu-ui-macos.dmg",
      tag: "v0.23.0-hexu-8",
      sha256: "abc123",
    });
    const migratedTarget = macAppTarget(root, legacyFound, systemApps);
    expect(migratedTarget).toBe(join(systemApps, "hexu.app"));
    expect(legacyMacAppPath(migratedTarget, legacyFound)).toBe(legacyBundle);

    // Existing ~/Applications/hexu-ui.app migrates inside ~/Applications.
    const userLegacy = join(userApps, "hexu.app");
    expect(
      macAppTarget(
        root,
        { kind: "macos-app", path: userLegacy, asset: "hexu-ui-macos.dmg" },
        systemApps,
      ),
    ).toBe(join(userApps, "hexu.app"));

    // Once hexu.app exists beside a stale hexu-ui.app record, detection prefers hexu.app.
    const newBundle = join(systemApps, "hexu.app");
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
    expect(macAppTarget(root, undefined, systemApps)).toBe(join(systemApps, "hexu.app"));
    expect(macAppTarget(root, undefined, join(root, "missing-apps"))).toBe(
      join(root, "Applications", "hexu.app"),
    );

    const readOnlyApps = join(root, "ReadOnlyApps");
    mkdirSync(readOnlyApps, { recursive: true });
    chmodSync(readOnlyApps, 0o555);
    try {
      if (process.getuid?.() !== 0) {
        expect(macAppTarget(root, undefined, readOnlyApps)).toBe(
          join(root, "Applications", "hexu.app"),
        );
      }
    } finally {
      chmodSync(readOnlyApps, 0o755);
    }

    // DMG bundle lookup accepts both hexu.app and legacy hexu-ui.app.
    const dmgNew = join(root, "dmg-new");
    const dmgOld = join(root, "dmg-old");
    const dmgEmpty = join(root, "dmg-empty");
    mkdirSync(join(dmgNew, "hexu.app"), { recursive: true });
    mkdirSync(join(dmgOld, "hexu.app"), { recursive: true });
    mkdirSync(dmgEmpty, { recursive: true });
    expect(findMacDmgBundle(dmgNew)).toBe(join(dmgNew, "hexu.app"));
    expect(findMacDmgBundle(dmgOld)).toBe(join(dmgOld, "hexu.app"));
    expect(findMacDmgBundle(dmgEmpty)).toBeUndefined();
  });
});

describe("standalone CLI releases", () => {
  test("orders versions and rebuilds numerically and keeps host assets on their own tracks", () => {
    expect(isNewerTag("hexu-v1.0.0", "v0.23.0-hexu-12")).toBe(true);
    expect(isNewerTag("hexu-v1.0.0", "v9.0.0-hexu-12")).toBe(true);
    expect(isNewerTag("hexu-v1.0.1", "hexu-v1.0.0")).toBe(true);
    expect(isNewerTag("hexu-v1.0.0-10", "hexu-v1.0.0-2")).toBe(true);
    expect(newerHexuRelease("hexu-v1.0.0", "1.0.0")).toBe(false);
    expect(newerHexuRelease("hexu-v1.0.0-1", "1.0.0")).toBe(true);
    expect(newerHexuRelease("hexu-v1.0.0", "hexu-v1.0.1")).toBe(false);
    expect(newerHexuRelease("v9.1.0-hexu-1", "hexu-v1.0.0")).toBe(false);

    const hexuAsset = "hexu-linux-x64";
    const uiAsset = "hexu-ui-linux-x64";
    const daemonAssets = ["hexud-linux-x64", hexuAsset];
    const assets = [...daemonAssets, uiAsset].map((name) => ({ name }));
    const releases = [
      { tag_name: "hexu-v1.0.2", assets, draft: true },
      { tag_name: "hexu-v1.0.3", assets, prerelease: true },
      { tag_name: "hexu-v1.0.4-0", assets },
      { tag_name: "hexu-v1.0.5", assets: [{ name: "hexu-darwin-x64" }] },
      { tag_name: "hexu-v1.0.1", assets },
      { tag_name: "hexu-ui-v1.0.0", assets },
      { tag_name: "hexu-v1.0.0", assets },
      { tag_name: "v0.23.2-hexu-1", assets },
    ];
    expect(resolveReleaseTags({ releases, hexuAsset, uiAsset, daemonAssets })).toEqual({
      hexuTag: "hexu-v1.0.1", uiTag: "hexu-ui-v1.0.0", daemonTag: "v0.23.2-hexu-1",
    });
    expect(resolveReleaseTags({ fallbackLatest: "hexu-v1.0.0", daemonAssets }).daemonTag).toBeUndefined();
  });

  test("component shortcuts work with --check and reject conflicting selections", () => {
    for (const target of ["hexu", "ui", "daemon"]) {
      const flag = "--only-" + target;
      expect(parse(["update", "--check", flag]).args.only).toBe(target);
      expect(JSON.stringify(schema(["update"]))).toContain(flag);
    }
    expect(() => parse(["update", "--only-hexu", "--only-daemon"])).toThrow("only one");
    expect(() => parse(["upgrade", "--only-hexu", "--only", "ui"])).toThrow("only one");
  });

  test("checks the selected CLI release and refuses a downgrade despite different checksums", () => {
    const input = {
      latestTag: "v0.23.2-hexu-1", latestHexuTag: "hexu-v1.0.1", latestUiTag: "hexu-ui-v1.0.2",
      currentTag: undefined, hexuVersion: "hexu-v1.0.0", hasPaseo: false,
      selfSha256: "old", remoteHexuSha256: "new", installedUi: undefined, remoteUiSha256: "new-ui",
      uiSupported: true, only: normalizeUpdateTarget(parse(["update", "--only-hexu"]).args.only),
    };
    const report = buildUpdateCheckReport(input);
    expect(report.hexu_tag).toBe(input.latestHexuTag);
    expect(report.hexu_update_available).toBe(true);
    expect(report.paseo_update_available).toBe(false);
    expect(report.hexu_ui_update_available).toBe(false);
    expect(formatUpdateCheckText(report)).toContain("hexu-v1.0.0 -> hexu-v1.0.1");
    expect(buildUpdateCheckReport({ ...input, only: undefined }).hexu_update_available).toBe(true);
    expect(buildUpdateCheckReport({ ...input, hexuVersion: "hexu-v1.0.2" }).update_available).toBe(false);
    expect(buildUpdateCheckReport({ ...input, latestHexuTag: undefined }).update_available).toBe(false);
  });

  test.skipIf(process.platform === "win32")("self-update verifies the checksum and version before an atomic rename", () => {
    const dir = makeRoot();
    const self = join(dir, "hexu");
    const old = join(dir, "original");
    writeFileSync(self, "old");
    linkSync(self, old);
    const tag = "hexu-v1.0.1";
    const good = Buffer.from('#!/bin/sh\n[ "$1" = --version ] || exit 2\necho hexu-v1.0.1\n');
    const bad = Buffer.from("#!/bin/sh\nexit 1\n");
    expect(() => replaceHexu(self, good, "wrong", tag)).toThrow("checksum");
    expect(() => replaceHexu(self, bad, sha256Bytes(bad), tag)).toThrow("version");
    expect(() => replaceHexu(self, good, sha256Bytes(good), "hexu-v1.0.2")).toThrow("version");
    expect(readFileSync(self, "utf8")).toBe("old");
    expect(readdirSync(dir).sort()).toEqual(["original", "hexu"]);
    replaceHexu(self, good, sha256Bytes(good), tag);
    expect(readFileSync(self)).toEqual(good);
    expect(readFileSync(old, "utf8")).toBe("old");
    expect(readdirSync(dir).sort()).toEqual(["original", "hexu"]);
  });
});

describe("buildUpdateCheckReport and CLI parsing", () => {
  test("computes per-component availability and respects --only filters", () => {
    const full = buildUpdateCheckReport({
      latestHexuTag: "hexu-v1.0.0",
      latestTag: "v0.23.0-hexu-9",
      currentTag: "v0.23.0-hexu-8",
      hexuVersion: "v0.23.0-hexu-8",
      hasPaseo: true,
      selfSha256: "aaa",
      remoteHexuSha256: "bbb",
      installedUi: {
        kind: "hexu-binary",
        path: "/opt/hexu-ui",
        asset: "hexu-ui-linux-x64",
        tag: "v0.23.0-hexu-8",
        sha256: "111",
      },
      remoteUiSha256: "222",
      uiSupported: true,
      only: undefined,
    });
    expect(full.hexu_update_available).toBe(true);
    expect(full.paseo_update_available).toBe(true);
    expect(full.hexu_ui_update_available).toBe(true);
    expect(full.update_available).toBe(true);
    expect(formatUpdateCheckText(full)).toContain("latest release: v0.23.0-hexu-9");

    const onlyHexuUi = buildUpdateCheckReport({
      latestTag: "v0.23.0-hexu-9",
      currentTag: "v0.23.0-hexu-8",
      hexuVersion: "v0.23.0-hexu-8",
      hasPaseo: true,
      selfSha256: "aaa",
      remoteHexuSha256: "bbb",
      installedUi: {
        kind: "hexu-binary",
        path: "/opt/hexu-ui",
        asset: "hexu-ui-linux-x64",
        tag: "v0.23.0-hexu-9",
        sha256: "222",
      },
      remoteUiSha256: "222",
      uiSupported: true,
      only: "hexu-ui",
    });
    expect(onlyHexuUi.hexu_update_available).toBe(false);
    expect(onlyHexuUi.paseo_update_available).toBe(false);
    expect(onlyHexuUi.hexu_ui_update_available).toBe(false);
    expect(onlyHexuUi.update_available).toBe(false);
  });

  test("parses update --check, --only (including ui and daemon aliases), and --appimage flags", () => {
    const check = parse(["update", "--check", "--json"]);
    expect(check.command).toBe("update");
    expect(check.args.check).toBe("true");

    const only = parse(["update", "--only", "hexu-ui", "--appimage"]);
    expect(only.args.only).toBe("hexu-ui");
    expect(only.args.appimage).toBe("true");

    const onlyUi = parse(["update", "--only", "ui"]);
    expect(onlyUi.args.only).toBe("ui");
    expect(normalizeUpdateTarget(onlyUi.args.only)).toBe("hexu-ui");

    const onlyDaemon = parse(["update", "--only", "daemon"]);
    expect(onlyDaemon.args.only).toBe("daemon");
    expect(normalizeUpdateTarget(onlyDaemon.args.only)).toBe("hexud");
    expect(normalizeUpdateTarget("hexu")).toBe("hexu");
    expect(normalizeUpdateTarget(undefined)).toBeUndefined();

    const installImg = parse(["install", "--appimage"]);
    expect(installImg.command).toBe("install");
    expect(installImg.args.appimage).toBe("true");
  });

  test("resolves decoupled hexu-ui-v* and v*-hexu-* releases independently with make_latest: false fallback", () => {
    expect(isNewerTag("hexu-ui-v1.0.0", "v0.23.0-hexu-12")).toBe(true);
    expect(isNewerTag("hexu-ui-v1.0.1", "hexu-ui-v1.0.0")).toBe(true);
    expect(isNewerTag("v0.23.0-hexu-12", "hexu-ui-v1.0.0")).toBe(false);
    expect(isNewerTag("v1.0.0-hexu-1", "hexu-ui-v1.0.0")).toBe(false);
    expect(compareReleaseTags("hexu-ui-v1.0.0", "hexu-ui-v1.0.0")).toBe(0);

    const mixed: GitHubRelease[] = [
      {
        tag_name: "hexu-ui-v1.0.2",
        draft: true,
        prerelease: false,
        assets: [{ name: "hexu-ui-linux-x64" }],
      },
      {
        tag_name: "hexu-ui-v1.0.2-rc1",
        draft: false,
        prerelease: true,
        assets: [{ name: "hexu-ui-linux-x64" }],
      },
      {
        tag_name: "hexu-ui-v1.0.1",
        draft: false,
        prerelease: false,
        assets: [{ name: "hexu-ui-linux-x64" }, { name: "hexu-ui-windows-x64.exe" }],
      },
      {
        tag_name: "hexu-ui-v1.0.0",
        draft: false,
        prerelease: false,
        assets: [{ name: "hexu-ui-linux-x64" }, { name: "hexu-ui-macos.dmg" }],
      },
      {
        tag_name: "v0.23.0-hexu-12",
        draft: false,
        prerelease: false,
        assets: [
          { name: "hexu-linux-x64" },
          { name: "hexud-linux-x64" },
          { name: "hexu-ui-linux-x64" },
          { name: "hexu-ui-macos.dmg" },
        ],
      },
    ];

    expect(selectLatestUiRelease(mixed, "hexu-ui-linux-x64")).toBe("hexu-ui-v1.0.1");
    expect(selectLatestUiRelease(mixed, "hexu-ui-macos.dmg")).toBe("hexu-ui-v1.0.0");
    expect(selectLatestDaemonRelease(mixed, ["hexud-linux-x64", "hexu-linux-x64"])).toBe("v0.23.0-hexu-12");

    // Combined resolution with /releases/latest staying on v0.23.0-hexu-12 (make_latest: false on hexu-ui-v*).
    expect(
      resolveReleaseTags({
        releases: mixed,
        fallbackLatest: "v0.23.0-hexu-12",
        uiAsset: "hexu-ui-linux-x64",
        daemonAssets: ["hexud-linux-x64", "hexu-linux-x64"],
      }),
    ).toEqual({
      daemonTag: "v0.23.0-hexu-12",
      uiTag: "hexu-ui-v1.0.1",
    });

    // API unavailable: falls back cleanly to /releases/latest for both daemon and UI.
    expect(
      resolveReleaseTags({
        releases: undefined,
        fallbackLatest: "v0.23.0-hexu-12",
        uiAsset: "hexu-ui-linux-x64",
        daemonAssets: ["hexud-linux-x64", "hexu-linux-x64"],
      }),
    ).toEqual({
      daemonTag: "v0.23.0-hexu-12",
      uiTag: "v0.23.0-hexu-12",
    });

    // /releases/latest pointing at a hexu-ui-v* tag still resolves the daemon from the releases list.
    expect(
      resolveReleaseTags({
        releases: mixed,
        fallbackLatest: "hexu-ui-v1.0.1",
        daemonAssets: ["hexud-linux-x64"],
      }),
    ).toEqual({
      daemonTag: "v0.23.0-hexu-12",
      uiTag: "v0.23.0-hexu-12",
    });
  });

  test("reports separate daemon and hexu versions and avoids downgrading newer hexu-ui-v* on fallback", () => {
    const decoupled = buildUpdateCheckReport({
      latestTag: "v0.23.0-hexu-12",
      latestUiTag: "hexu-ui-v1.0.0",
      currentTag: "v0.23.0-hexu-12",
      hexuVersion: "v0.23.0-hexu-12",
      hasPaseo: true,
      selfSha256: "aaa",
      remoteHexuSha256: "aaa",
      installedUi: {
        kind: "hexu-binary",
        path: "/opt/hexu-ui",
        asset: "hexu-ui-linux-x64",
        tag: "v0.23.0-hexu-12",
        sha256: "old-ui",
      },
      remoteUiSha256: "new-ui",
      uiSupported: true,
      only: undefined,
    });
    expect(decoupled.tag).toBe("v0.23.0-hexu-12");
    expect(decoupled.hexu_ui_tag).toBe("hexu-ui-v1.0.0");
    expect(decoupled.current_hexu_ui_tag).toBe("v0.23.0-hexu-12");
    expect(decoupled.paseo_update_available).toBe(false);
    expect(decoupled.hexu_update_available).toBe(false);
    expect(decoupled.hexu_ui_update_available).toBe(true);
    expect(decoupled.update_available).toBe(true);
    const text = formatUpdateCheckText(decoupled);
    expect(text).toContain("latest release: v0.23.0-hexu-12 (hexu-ui: hexu-ui-v1.0.0)");
    expect(text).toContain("hexu-ui: update available (v0.23.0-hexu-12 -> hexu-ui-v1.0.0)");

    // `--only ui` displays only the hexu-ui release tag.
    const uiOnly = buildUpdateCheckReport({
      latestTag: "v0.23.0-hexu-12",
      latestUiTag: "hexu-ui-v1.0.1",
      currentTag: "v0.23.0-hexu-12",
      hexuVersion: "v0.23.0-hexu-12",
      hasPaseo: true,
      selfSha256: "aaa",
      remoteHexuSha256: "bbb",
      installedUi: {
        kind: "hexu-binary",
        path: "/opt/hexu-ui",
        asset: "hexu-ui-linux-x64",
        tag: "hexu-ui-v1.0.0",
        sha256: "v100",
      },
      remoteUiSha256: "v101",
      uiSupported: true,
      only: normalizeUpdateTarget("ui"),
    });
    expect(uiOnly.hexu_ui_update_available).toBe(true);
    expect(uiOnly.paseo_update_available).toBe(false);
    expect(formatUpdateCheckText(uiOnly)).toContain("latest hexu-ui release: hexu-ui-v1.0.1");
    expect(formatUpdateCheckText(uiOnly)).toContain("hexu-ui: update available (hexu-ui-v1.0.0 -> hexu-ui-v1.0.1)");

    // `--only daemon` ignores hexu-ui updates.
    const daemonOnly = buildUpdateCheckReport({
      latestTag: "v0.23.0-hexu-12",
      latestUiTag: "hexu-ui-v1.0.1",
      currentTag: "v0.23.0-hexu-12",
      hexuVersion: "v0.23.0-hexu-12",
      hasPaseo: true,
      selfSha256: "aaa",
      remoteHexuSha256: "aaa",
      installedUi: {
        kind: "hexu-binary",
        path: "/opt/hexu-ui",
        asset: "hexu-ui-linux-x64",
        tag: "v0.23.0-hexu-12",
        sha256: "old",
      },
      remoteUiSha256: "new",
      uiSupported: true,
      only: normalizeUpdateTarget("daemon"),
    });
    expect(daemonOnly.paseo_update_available).toBe(false);
    expect(daemonOnly.hexu_ui_update_available).toBe(false);
    expect(daemonOnly.update_available).toBe(false);

    // Installed hexu-ui-v1.0.0 must not be downgraded when API fallback returns older v0.23.0-hexu-12.
    const fallbackNoDowngrade = buildUpdateCheckReport({
      latestTag: "v0.23.0-hexu-12",
      latestUiTag: "v0.23.0-hexu-12",
      currentTag: "v0.23.0-hexu-12",
      hexuVersion: "v0.23.0-hexu-12",
      hasPaseo: true,
      selfSha256: "aaa",
      remoteHexuSha256: "aaa",
      installedUi: {
        kind: "hexu-binary",
        path: "/opt/hexu-ui",
        asset: "hexu-ui-linux-x64",
        tag: "hexu-ui-v1.0.0",
        sha256: "v100",
      },
      remoteUiSha256: "old-v023",
      uiSupported: true,
      only: undefined,
    });
    expect(fallbackNoDowngrade.hexu_ui_update_available).toBe(false);
    expect(fallbackNoDowngrade.update_available).toBe(false);
  });
});
