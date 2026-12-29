import { afterEach, describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  buildUpdateCheckReport,
  detectInstalledUi,
  formatUpdateCheckText,
  macAppTarget,
  sha256Bytes,
  uiAssetSpec,
  windowsShimText,
  windowsUiShimTarget,
} from "./updates.ts";
import { parse } from "./cli.ts";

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
    expect(uiAssetSpec("darwin-arm64", false)?.asset).toBe("tpui-macos.dmg");
    expect(uiAssetSpec("darwin-x64", false)?.asset).toBe("tpui-macos.dmg");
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

  test("detects macOS TPUI.app and reads external tpui-macos.json without modifying the bundle", () => {
    const root = makeRoot();
    const prefix = join(root, ".local");
    const opt = join(prefix, "opt", "turbopaseo");
    const apps = join(root, "Applications");
    const bundle = join(apps, "TPUI.app");
    mkdirSync(opt, { recursive: true });
    mkdirSync(bundle, { recursive: true });
    writeFileSync(
      join(opt, "tpui-macos.json"),
      JSON.stringify({ tag: "v0.23.0-tp-8", sha256: "abc123", path: bundle }),
    );

    const found = detectInstalledUi({
      host: "darwin-arm64",
      prefix,
      homeDir: root,
      macApplicationsDirs: [apps],
    });
    expect(found).toEqual({
      kind: "macos-app",
      path: bundle,
      asset: "tpui-macos.dmg",
      tag: "v0.23.0-tp-8",
      sha256: "abc123",
    });
    expect(macAppTarget(root, found)).toBe(bundle);
    expect(macAppTarget(root, undefined)).toBe(join(root, "Applications", "TPUI.app"));
  });
});

describe("buildUpdateCheckReport and CLI parsing", () => {
  test("computes per-component availability and respects --only filters", () => {
    const full = buildUpdateCheckReport({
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

  test("parses update --check, --only, and --appimage flags", () => {
    const check = parse(["update", "--check", "--json"]);
    expect(check.command).toBe("update");
    expect(check.args.check).toBe("true");

    const only = parse(["update", "--only", "tpui", "--appimage"]);
    expect(only.args.only).toBe("tpui");
    expect(only.args.appimage).toBe("true");

    const installImg = parse(["install", "--appimage"]);
    expect(installImg.command).toBe("install");
    expect(installImg.args.appimage).toBe("true");
  });
});
