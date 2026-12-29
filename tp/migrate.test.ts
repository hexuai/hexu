import { afterEach, describe, expect, test } from "bun:test";
import {
  chmodSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readlinkSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  formatMigrateText,
  rewriteLaunchdPlist,
  rewriteSystemdExecStart,
  runMigrate,
} from "./migrate.ts";
import type { CommandResult, MigrateContext } from "./migrate.ts";

const tempRoots: string[] = [];

afterEach(() => {
  while (tempRoots.length > 0) {
    const dir = tempRoots.pop()!;
    rmSync(dir, { recursive: true, force: true });
  }
});

interface Fixture {
  root: string;
  homeDir: string;
  prefix: string;
  binDir: string;
  optDir: string;
  releaseDir: string;
  paseoHome: string;
  xdgConfigHome: string;
  xdgDataHome: string;
  ctx: MigrateContext;
  commandsRun: Array<{ cmd: string; args: string[] }>;
  daemonSwitched: boolean;
}

function makeFixture(opts?: {
  platform?: string;
  installRelease?: boolean;
  linkBinaries?: boolean;
  includePrefixOnPath?: boolean;
  extraPathPrefix?: string[];
  extraPathSuffix?: string[];
  tpVersion?: string;
  isInteractive?: boolean;
  commandHandler?: (cmd: string, args: string[]) => CommandResult;
}): Fixture {
  const platform = opts?.platform ?? "linux";
  const win = platform === "win32";
  const root = mkdtempSync(join(tmpdir(), "tp-migrate-test-"));
  tempRoots.push(root);

  const homeDir = join(root, "home");
  const prefix = join(homeDir, ".local");
  const binDir = join(prefix, "bin");
  const optDir = join(prefix, "opt", "turbopaseo");
  const releaseName = `paseo-0.23.0-porffor-${win ? "windows-x64" : platform === "darwin" ? "darwin-arm64" : "linux-x64"}`;
  const releaseDir = join(optDir, releaseName);
  const paseoHome = join(homeDir, ".paseo");
  const xdgConfigHome = join(homeDir, ".config");
  const xdgDataHome = join(homeDir, ".local", "share");

  mkdirSync(homeDir, { recursive: true });
  mkdirSync(binDir, { recursive: true });
  mkdirSync(paseoHome, { recursive: true, mode: 0o700 });
  if (!win) chmodSync(paseoHome, 0o700);
  mkdirSync(xdgConfigHome, { recursive: true });
  mkdirSync(xdgDataHome, { recursive: true });

  const installRelease = opts?.installRelease ?? true;
  const linkBinaries = opts?.linkBinaries ?? true;
  if (installRelease) {
    mkdirSync(releaseDir, { recursive: true });
    const binName = win ? "paseo-tp.exe" : "paseo-tp";
    writeFileSync(join(releaseDir, binName), "#!/bin/sh\necho tp\n");
    writeFileSync(join(releaseDir, ".tp-tag"), "v0.23.0-tp-1\n");
    if (win) {
      writeFileSync(join(optDir, "current"), `${releaseName}\n`);
    } else {
      symlinkSync(releaseName, join(optDir, "current"));
    }
    if (linkBinaries) {
      if (win) {
        const target = join(releaseDir, "paseo-tp.exe");
        writeFileSync(join(binDir, "paseo-tp.cmd"), `@echo off\r\nREM turbopaseo\r\n"${target}" %*\r\n`);
        writeFileSync(join(binDir, "paseo.cmd"), `@echo off\r\nREM turbopaseo\r\n"${target}" %*\r\n`);
      } else {
        symlinkSync(join(optDir, "current", "paseo-tp"), join(binDir, "paseo-tp"));
        symlinkSync(join(optDir, "current", "paseo-tp"), join(binDir, "paseo"));
      }
    }
  }

  writeFileSync(join(binDir, win ? "tp.exe" : "tp"), "#!/bin/sh\n");
  writeFileSync(join(paseoHome, "config.json"), JSON.stringify({ daemon: { listen: "127.0.0.1:6767" } }));

  const pathParts: string[] = [
    ...(opts?.extraPathPrefix ?? []),
    ...(opts?.includePrefixOnPath === false ? [] : [binDir]),
    ...(opts?.extraPathSuffix ?? []),
  ];
  const delim = win ? ";" : ":";
  const commandsRun: Array<{ cmd: string; args: string[] }> = [];
  const fixture: Fixture = {
    root,
    homeDir,
    prefix,
    binDir,
    optDir,
    releaseDir,
    paseoHome,
    xdgConfigHome,
    xdgDataHome,
    commandsRun,
    daemonSwitched: false,
    ctx: {
      platform,
      homeDir,
      prefix,
      paseoHome,
      env: {
        HOME: homeDir,
        PATH: pathParts.join(delim),
        SHELL: "/bin/zsh",
      },
      selfPath: join(binDir, win ? "tp.exe" : "tp"),
      tpVersion: opts?.tpVersion ?? "v0.23.0-tp-1",
      xdgConfigHome,
      xdgDataHome,
      tpConfigPath: join(xdgConfigHome, "turbopaseo", "config.json"),
      systemPaths: {
        systemdSystemDirs: [join(root, "etc", "systemd", "system")],
        launchdSystemDirs: [join(root, "Library", "LaunchDaemons")],
        homebrewRoots: [join(root, "opt", "homebrew")],
        nixProfileBins: [join(root, "nix-profile", "bin")],
        flatpakDirs: [join(root, "flatpak", "app")],
        globalNpmRoots: [join(root, "usr-local-lib-node_modules")],
        desktopAppDirs: [join(root, "Applications")],
        procRoot: join(root, "proc"),
        pacmanDb: join(root, "var", "lib", "pacman"),
        dpkgStatus: join(root, "var", "lib", "dpkg", "status"),
        rpmDbs: [join(root, "var", "lib", "rpm")],
        systemdRuntime: join(root, "run", "systemd", "system"),
      },
      probeSystemPackages: true,
      runCommand: (cmd, args) => {
        commandsRun.push({ cmd, args });
        if (opts?.commandHandler) return opts.commandHandler(cmd, args);
        return { status: 1, stdout: "", stderr: "" };
      },
      observeDaemonFn: () => ({
        daemon: { running: false, pid: null, listen: null, limits: null },
        worker: null,
        desktop: false,
        connection: undefined,
      }),
      listenOwnershipFn: () => "no_listener",
      processExecutableFn: () => null,
      processCmdlineFn: () => null,
      isPidRunningFn: () => false,
      currentBootIdFn: () => "boot-current",
      uptimeSecFn: () => 3600,
      promptConfirmFn: () => false,
      isInteractive: opts?.isInteractive ?? false,
      uid: 1000,
      switchDaemonFn: () => {
        fixture.daemonSwitched = true;
      },
    },
  };
  return fixture;
}

describe("tp migrate", () => {
  test("clean TurboPaseo install reports zero blockers and zero warnings", async () => {
    const f = makeFixture();
    const report = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: false, includeDaemon: false });
    expect(report.counts.blockers).toBe(0);
    expect(report.counts.warnings).toBe(0);
    expect(report.actions).toEqual([]);
    expect(report.changed).toBe(false);
    expect(report.path_entries.map((e) => e.name)).toContain("paseo-tp");
    expect(report.path_entries.every((e) => !e.shadows_tp)).toBe(true);
  });

  test("detects PATH shadowing by npm global and bun global, missing prefix, and duplicate tp", async () => {
    const f = makeFixture({ includePrefixOnPath: false });
    const npmBin = join(f.root, "npm-global", "bin");
    const bunBin = join(f.homeDir, ".bun", "bin");
    const usrBin = join(f.root, "usr", "bin");
    mkdirSync(npmBin, { recursive: true });
    mkdirSync(bunBin, { recursive: true });
    mkdirSync(usrBin, { recursive: true });

    const npmPkg = join(f.root, "npm-global", "lib", "node_modules", "@getpaseo", "cli", "bin");
    mkdirSync(npmPkg, { recursive: true });
    writeFileSync(join(npmPkg, "paseo"), "#!/usr/bin/env node\n");
    symlinkSync(join(npmPkg, "paseo"), join(npmBin, "paseo"));

    writeFileSync(join(bunBin, "paseo-bun"), "#!/usr/bin/env bun\n");
    writeFileSync(join(usrBin, "tp"), "#!/bin/sh\n");

    f.ctx.env.PATH = [npmBin, bunBin, usrBin, f.binDir].join(":");
    const report = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });

    const ids = report.findings.map((item) => item.id);
    expect(ids).toContain("path.shadowed_paseo");
    expect(ids).toContain("path.paseo_bun_present");
    expect(ids).toContain("path.shadowed_tp");

    const shadowed = report.findings.find((item) => item.id === "path.shadowed_paseo")!;
    expect(shadowed.severity).toBe("blocker");
    expect(shadowed.source).toBe("npm-global");
    expect(shadowed.manual_command).toBe("npm uninstall -g @getpaseo/cli");
    expect(report.path_entries[0].path).toBe(join(npmBin, "paseo"));
    expect(report.path_entries[0].shadows_tp).toBe(true);
  });

  test("detects missing TP_PREFIX/bin on PATH, legacy ~/.local/turbopaseo, and old tp version", async () => {
    const f = makeFixture({ includePrefixOnPath: false, tpVersion: "v0.22.4-13" });
    mkdirSync(join(f.homeDir, ".local", "turbopaseo", "bin"), { recursive: true });

    const report = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });
    const ids = report.findings.map((item) => item.id);
    expect(ids).toContain("path.missing_prefix_bin");
    expect(ids).toContain("path.legacy_apart_prefix");
    expect(ids).toContain("path.old_tp_version");
    expect(report.manual_steps).toContain("tp update && tp update");
  });

  test("backs up foreign bin/paseo and bin/paseo-tp, removes broken symlinks, and is idempotent", async () => {
    const f = makeFixture({ linkBinaries: false });
    const paseoLink = join(f.binDir, "paseo");
    const paseoTpLink = join(f.binDir, "paseo-tp");
    const brokenBun = join(f.binDir, "paseo-bun");

    writeFileSync(paseoLink, "#!/usr/bin/env node\n// legacy paseo\n");
    symlinkSync("/nonexistent/other/paseo-tp", paseoTpLink);
    symlinkSync("/nonexistent/paseo-bun", brokenBun);

    // Dry-run must not modify anything
    const dry = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: true, includeDaemon: false });
    expect(dry.changed).toBe(false);
    expect(dry.applied).toEqual([]);
    expect(dry.skipped.length).toBe(3);
    expect(dry.skipped.every((s) => s.detail === "dry-run")).toBe(true);
    expect(readFileSync(paseoLink, "utf8")).toContain("legacy paseo");
    expect(lstatSync(brokenBun).isSymbolicLink()).toBe(true);

    // Apply fixes
    const fixed = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(fixed.changed).toBe(true);
    expect(fixed.applied.length).toBe(3);
    expect(readlinkSync(paseoLink)).toBe(join(f.optDir, "current", "paseo-tp"));
    expect(readlinkSync(paseoTpLink)).toBe(join(f.optDir, "current", "paseo-tp"));
    expect(existsSync(`${paseoLink}.pre-tp-migrate.bak`)).toBe(true);
    expect(readFileSync(`${paseoLink}.pre-tp-migrate.bak`, "utf8")).toContain("legacy paseo");
    expect(lstatSync(`${paseoTpLink}.pre-tp-migrate.bak`).isSymbolicLink()).toBe(true);
    expect(() => lstatSync(brokenBun)).toThrow();

    // Idempotent second run
    const second = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(second.changed).toBe(false);
    expect(second.applied).toEqual([]);
    expect(second.counts.blockers).toBe(0);
    expect(second.counts.warnings).toBe(0);
  });

  test("detects pacman, dpkg, rpm, homebrew, nix, flatpak, npm/bun/pnpm/yarn and nvm/volta shims without modifying them", async () => {
    const f = makeFixture({
      commandHandler: (cmd, args) => {
        if (cmd === "pacman") return { status: 0, stdout: "paseo-bun-bin 0.22.0-1\nturbopaseo 0.23.0-2\n", stderr: "" };
        if (cmd === "dpkg-query") return { status: 0, stdout: "install ok installed\tpaseo\n", stderr: "" };
        if (cmd === "rpm" && args[1] === "paseo-bun") return { status: 0, stdout: "paseo-bun-0.22.0-1\n", stderr: "" };
        return { status: 1, stdout: "", stderr: "" };
      },
    });
    mkdirSync(f.ctx.systemPaths.pacmanDb, { recursive: true });
    mkdirSync(join(f.root, "var", "lib", "dpkg"), { recursive: true });
    writeFileSync(f.ctx.systemPaths.dpkgStatus, "");
    mkdirSync(f.ctx.systemPaths.rpmDbs[0], { recursive: true });

    mkdirSync(join(f.ctx.systemPaths.homebrewRoots[0], "Cellar", "paseo"), { recursive: true });
    mkdirSync(f.ctx.systemPaths.nixProfileBins[0], { recursive: true });
    writeFileSync(join(f.ctx.systemPaths.nixProfileBins[0], "paseo"), "");
    mkdirSync(join(f.ctx.systemPaths.flatpakDirs[0], "sh.paseo.Desktop"), { recursive: true });
    mkdirSync(join(f.ctx.systemPaths.flatpakDirs[0], "io.github.maci0.tpui"), { recursive: true });
    mkdirSync(join(f.ctx.systemPaths.globalNpmRoots[0], "@getpaseo", "cli"), { recursive: true });
    mkdirSync(join(f.homeDir, ".bun", "install", "global", "node_modules", "@getpaseo", "cli"), { recursive: true });
    mkdirSync(join(f.xdgDataHome, "pnpm"), { recursive: true });
    writeFileSync(join(f.xdgDataHome, "pnpm", "paseo"), "#!/bin/sh\n");
    mkdirSync(join(f.xdgConfigHome, "yarn", "global", "node_modules", "@getpaseo", "cli"), { recursive: true });
    mkdirSync(join(f.homeDir, ".nvm", "versions", "node", "v22.16.0", "bin"), { recursive: true });
    writeFileSync(join(f.homeDir, ".nvm", "versions", "node", "v22.16.0", "bin", "paseo"), "#!/bin/sh\n");

    const report = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    const ids = report.findings.map((item) => item.id);
    expect(ids).toContain("packages.pacman_paseo");
    expect(ids).toContain("packages.pacman_turbopaseo");
    expect(ids).toContain("packages.dpkg_paseo");
    expect(ids).toContain("packages.rpm_paseo");
    expect(ids).toContain("packages.homebrew");
    expect(ids).toContain("packages.nix_profile");
    expect(ids).toContain("packages.flatpak_paseo");
    expect(ids).toContain("packages.npm_global");
    expect(ids).toContain("packages.bun_global");
    expect(ids).toContain("packages.pnpm_global");
    expect(ids).toContain("packages.yarn_global");
    expect(ids).toContain("packages.version_manager_shim");
    // io.github.maci0.tpui must NOT be flagged as a conflicting Flatpak Paseo app
    expect(report.findings.some((item) => item.path?.includes("io.github.maci0.tpui"))).toBe(false);
    // All package findings are read-only and never auto-modified
    expect(report.findings.filter((item) => item.category === "packages").every((item) => !item.fixable)).toBe(true);
    expect(report.manual_steps).toContain("sudo pacman -R paseo-bun-bin");
    expect(report.manual_steps).toContain("sudo apt remove paseo");
    expect(report.manual_steps).toContain("sudo dnf remove paseo-bun");
    expect(report.manual_steps).toContain("brew uninstall paseo");
    expect(report.manual_steps).toContain("bun remove -g @getpaseo/cli");
    expect(report.changed).toBe(false);
  });

  test("detects, backs up, and rewrites user systemd unit without restarting daemon or touching system units", async () => {
    const f = makeFixture({
      commandHandler: (cmd, args) => {
        if (cmd === "systemctl" && args.includes("daemon-reload")) return { status: 0, stdout: "", stderr: "" };
        return { status: 1, stdout: "", stderr: "" };
      },
    });
    mkdirSync(f.ctx.systemPaths.systemdRuntime, { recursive: true });
    const userDir = join(f.xdgConfigHome, "systemd", "user");
    mkdirSync(userDir, { recursive: true });
    const unitFile = join(userDir, "paseo.service");
    const originalUnit = [
      "[Unit]",
      "Description=Paseo Daemon",
      "",
      "[Service]",
      "ExecStart=/usr/bin/node /usr/lib/node_modules/@getpaseo/cli/bin/paseo daemon run --home %h/.paseo",
      "Restart=on-failure",
      "",
    ].join("\n");
    writeFileSync(unitFile, originalUnit);

    // Also add a system-wide unit and custom tp config to verify both warnings
    const sysDir = f.ctx.systemPaths.systemdSystemDirs[0];
    mkdirSync(sysDir, { recursive: true });
    const sysUnit = join(sysDir, "paseo.service");
    writeFileSync(sysUnit, "[Service]\nExecStart=/usr/bin/paseo daemon run\n");
    mkdirSync(join(f.xdgConfigHome, "turbopaseo"), { recursive: true });
    writeFileSync(f.ctx.tpConfigPath, JSON.stringify({ memory: "8G" }));

    const report = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(report.changed).toBe(true);
    expect(report.findings.map((i) => i.id)).toContain("service.stale_systemd_user");
    expect(report.findings.map((i) => i.id)).toContain("service.systemd_system_unit");
    expect(report.findings.map((i) => i.id)).toContain("service.systemd_vs_tp_config");

    // Backup preserved verbatim, unit updated, daemon-reload called, restart NOT called, system unit untouched
    expect(readFileSync(`${unitFile}.pre-tp-migrate.bak`, "utf8")).toBe(originalUnit);
    expect(readFileSync(unitFile, "utf8")).toContain("ExecStart=%h/.local/bin/paseo-tp daemon run --home %h/.paseo");
    expect(readFileSync(sysUnit, "utf8")).toContain("/usr/bin/paseo");
    expect(f.commandsRun.some((c) => c.cmd === "systemctl" && c.args.includes("daemon-reload"))).toBe(true);
    expect(f.commandsRun.some((c) => c.cmd === "systemctl" && c.args.includes("restart"))).toBe(false);
    expect(report.manual_steps).toContain("systemctl --user restart paseo.service");

    // Re-running is idempotent: no stale systemd user unit reported anymore
    const second = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(second.findings.some((i) => i.id === "service.stale_systemd_user")).toBe(false);
    expect(second.changed).toBe(false);
  });

  test("respects zz-turbopaseo.conf drop-in override pointing to paseo-tp", async () => {
    const f = makeFixture();
    const userDir = join(f.xdgConfigHome, "systemd", "user");
    const dropInDir = join(userDir, "paseo.service.d");
    mkdirSync(dropInDir, { recursive: true });
    writeFileSync(join(userDir, "paseo.service"), "[Service]\nExecStart=/usr/bin/paseo daemon run\n");
    writeFileSync(
      join(dropInDir, "zz-turbopaseo.conf"),
      `[Service]\nExecStart=\nExecStart="/bin/zsh" "-ilc" "exec \\"$$0\\" \\"$$@\\"" "${join(f.binDir, "paseo-tp")}" "daemon" "run" "--home" "${f.paseoHome}"\n`,
    );

    const report = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });
    expect(report.findings.some((i) => i.id === "service.stale_systemd_user")).toBe(false);
  });

  test("rewrites systemd ExecStart across common formats and rejects unsafe compound commands", () => {
    expect(rewriteSystemdExecStart("/usr/bin/paseo daemon run --home %h/.paseo", "%h/.local/bin/paseo-tp")).toBe(
      "%h/.local/bin/paseo-tp daemon run --home %h/.paseo",
    );
    expect(
      rewriteSystemdExecStart(
        '/bin/zsh -ilc "exec %h/.bun/bin/paseo-bun daemon run --home %h/.paseo"',
        "%h/.local/bin/paseo-tp",
      ),
    ).toBe('/bin/zsh -ilc "exec %h/.local/bin/paseo-tp daemon run --home %h/.paseo"');
    expect(
      rewriteSystemdExecStart(
        '"/bin/zsh" "-ilc" "exec \\"$$0\\" \\"$$@\\"" "/home/u/.local/bin/paseo" "daemon" "run" "--home" "/home/u/.paseo"',
        "%h/.local/bin/paseo-tp",
      ),
    ).toBe('"/bin/zsh" "-ilc" "exec \\"$$0\\" \\"$$@\\"" "%h/.local/bin/paseo-tp" "daemon" "run" "--home" "/home/u/.paseo"');
    expect(rewriteSystemdExecStart('/bin/sh -c "foo && bar"', "%h/.local/bin/paseo-tp")).toBeNull();
  });

  test("detects, backs up, and rewrites macOS user LaunchAgent plist while leaving system plist alone", async () => {
    const f = makeFixture({ platform: "darwin" });
    const userAgents = join(f.homeDir, "Library", "LaunchAgents");
    const sysDaemons = f.ctx.systemPaths.launchdSystemDirs[0];
    mkdirSync(userAgents, { recursive: true });
    mkdirSync(sysDaemons, { recursive: true });

    const plistPath = join(userAgents, "sh.paseo.daemon.plist");
    const originalPlist = [
      '<?xml version="1.0" encoding="UTF-8"?>',
      "<plist version=\"1.0\"><dict>",
      "  <key>ProgramArguments</key>",
      "  <array>",
      "    <string>/usr/local/bin/node</string>",
      "    <string>/usr/local/lib/node_modules/@getpaseo/cli/bin/paseo</string>",
      "    <string>daemon</string>",
      "    <string>run</string>",
      "  </array>",
      "</dict></plist>",
    ].join("\n");
    writeFileSync(plistPath, originalPlist);
    writeFileSync(join(sysDaemons, "sh.paseo.system.plist"), originalPlist);

    const report = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(report.changed).toBe(true);
    expect(report.findings.map((i) => i.id)).toContain("service.stale_launchd_agent");
    expect(report.findings.map((i) => i.id)).toContain("service.launchd_system_plist");
    expect(readFileSync(`${plistPath}.pre-tp-migrate.bak`, "utf8")).toBe(originalPlist);
    const updated = readFileSync(plistPath, "utf8");
    expect(updated).toContain(`<string>${join(f.binDir, "paseo-tp")}</string>`);
    expect(updated).not.toContain("/usr/local/bin/node");
    expect(rewriteLaunchdPlist("<plist><dict></dict></plist>", "/x/paseo-tp")).toBeNull();
  });

  test("guards running foreign daemon: never stops without --include-daemon and --yes, refuses desktop-managed", async () => {
    const f = makeFixture();
    f.ctx.observeDaemonFn = () => ({
      daemon: { running: true, pid: 4242, listen: "127.0.0.1:6767", limits: null },
      worker: null,
      desktop: false,
      connection: undefined,
    });
    f.ctx.processExecutableFn = (pid) => (pid === 4242 ? "/usr/bin/node" : null);
    f.ctx.processCmdlineFn = (pid) => (pid === 4242 ? "/usr/bin/node /usr/lib/node_modules/@getpaseo/cli/bin/paseo daemon run" : null);

    // Without --include-daemon: never switches
    const r1 = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(f.daemonSwitched).toBe(false);
    const f1 = r1.findings.find((item) => item.id === "daemon.foreign_running")!;
    expect(f1.severity).toBe("blocker");
    expect(f1.source).toBe("Node.js Paseo");
    expect(f1.fixable).toBe(false);

    // With --include-daemon but WITHOUT --yes in non-interactive mode: skipped!
    const r2 = await runMigrate(f.ctx, { fix: true, yes: false, dryRun: false, includeDaemon: true });
    expect(f.daemonSwitched).toBe(false);
    expect(r2.skipped.some((s) => s.id === "daemon.switch_to_turbopaseo" && s.detail?.includes("--yes"))).toBe(true);

    // With --include-daemon AND --yes: switches!
    const r3 = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: true });
    expect(f.daemonSwitched).toBe(true);
    expect(r3.applied.some((a) => a.id === "daemon.switch_to_turbopaseo")).toBe(true);

    // Desktop-managed daemon: never auto-stopped even with --include-daemon --yes
    f.daemonSwitched = false;
    f.ctx.observeDaemonFn = () => ({
      daemon: { running: true, pid: 4242, listen: "127.0.0.1:6767", limits: null },
      worker: null,
      desktop: true,
      connection: undefined,
    });
    const r4 = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: true });
    expect(f.daemonSwitched).toBe(false);
    expect(r4.findings.some((item) => item.id === "daemon.desktop_managed")).toBe(true);
  });

  test("removes stale paseo.pid and reports occupied port", async () => {
    const f = makeFixture();
    const pidPath = join(f.paseoHome, "paseo.pid");
    writeFileSync(
      pidPath,
      JSON.stringify({ pid: 99999, startedAt: new Date().toISOString(), listen: "127.0.0.1:6767", bootId: "old-boot" }),
    );
    f.ctx.listenOwnershipFn = () => "occupied";

    const report = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(report.findings.map((i) => i.id)).toContain("daemon.stale_pid_lock");
    expect(report.findings.map((i) => i.id)).toContain("daemon.port_occupied");
    expect(existsSync(pidPath)).toBe(false);
  });

  test("checks external server plugins for clang, .local mDNS, transcribe.cpp, home permissions, shell rc, and unpack dirs", async () => {
    const f = makeFixture();
    const pluginDir = join(f.paseoHome, "plugins", "my-server-plugin");
    mkdirSync(pluginDir, { recursive: true });
    writeFileSync(join(pluginDir, "paseo-plugin.json"), JSON.stringify({ id: "my-server-plugin" }));
    writeFileSync(join(pluginDir, "index.server.ts"), "export default function() {}\n");

    writeFileSync(
      join(f.paseoHome, "config.json"),
      JSON.stringify({
        daemon: { listen: "mybox.local:6767", serviceProxy: { enabled: false } },
        plugins: { "my-server-plugin": { source: "directory", path: pluginDir, required: true } },
      }),
    );
    writeFileSync(join(f.paseoHome, "daemon.json"), "{}");
    chmodSync(f.paseoHome, 0o755);
    writeFileSync(join(f.releaseDir, "transcribe.json"), "{}");
    writeFileSync(join(f.homeDir, ".zshrc"), 'alias paseo="node /old/paseo"\nexport PASEO_HOME=~/.paseo-alt\n');

    // Standalone unpack dirs: one unused, one in use
    const unusedUnpack = join(f.xdgDataHome, "paseo-tp", "deadbeef00000001");
    const activeUnpack = join(f.xdgDataHome, "paseo-tp", "deadbeef00000002");
    mkdirSync(unusedUnpack, { recursive: true });
    mkdirSync(activeUnpack, { recursive: true });
    mkdirSync(join(f.optDir, ".stage"), { recursive: true });

    // Fake /proc with one process running from activeUnpack
    mkdirSync(join(f.ctx.systemPaths.procRoot, "5555"), { recursive: true });
    f.ctx.processExecutableFn = (pid) => (pid === 5555 ? join(activeUnpack, "paseo-daemon") : null);

    const report = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    const ids = report.findings.map((i) => i.id);
    expect(ids).toContain("plugins.missing_clang");
    expect(report.findings.find((i) => i.id === "plugins.missing_clang")!.severity).toBe("blocker");
    expect(ids).toContain("environment.mdns_local_hostname");
    expect(ids).toContain("environment.transcribe_missing");
    expect(ids).toContain("home.legacy_daemon_json");
    expect(ids).toContain("home.deprecated_service_proxy");
    expect(ids).toContain("home.loose_permissions");
    expect(ids).toContain("shell.alias_or_function");
    expect(ids).toContain("shell.env_override");
    expect(ids).toContain("cleanup.stale_standalone_unpack");
    expect(ids).toContain("cleanup.standalone_unpack_in_use");
    expect(ids).toContain("cleanup.opt_stage");

    // Verify safe fixes applied: home chmod 0700, unused unpack removed, .stage removed, in-use unpack kept
    expect(statSync(f.paseoHome).mode & 0o777).toBe(0o700);
    expect(existsSync(unusedUnpack)).toBe(false);
    expect(existsSync(activeUnpack)).toBe(true);
    expect(existsSync(join(f.optDir, ".stage"))).toBe(false);

    // Plant clang on PATH and confirm plugins.missing_clang switches to info note
    const clangBin = join(f.root, "clang-bin");
    mkdirSync(clangBin, { recursive: true });
    writeFileSync(join(clangBin, "clang"), "#!/bin/sh\n");
    f.ctx.env.PATH = `${f.binDir}:${clangBin}`;
    const afterClang = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });
    expect(afterClang.findings.some((i) => i.id === "plugins.missing_clang")).toBe(false);
    expect(afterClang.findings.some((i) => i.id === "plugins.server_compile_note")).toBe(true);
  });

  test("interactive TTY offers fixes without blocking in non-interactive mode", async () => {
    const f = makeFixture({ linkBinaries: false, isInteractive: false });
    writeFileSync(join(f.binDir, "paseo"), "other");
    let prompted = false;
    f.ctx.promptConfirmFn = () => {
      prompted = true;
      return true;
    };

    // Non-interactive inspect never prompts and never changes files
    const nonInteractive = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: false, includeDaemon: false });
    expect(prompted).toBe(false);
    expect(nonInteractive.changed).toBe(false);

    // Interactive TTY prompts and respects decline
    f.ctx.isInteractive = true;
    f.ctx.promptConfirmFn = () => {
      prompted = true;
      return false;
    };
    const declined = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: false, includeDaemon: false });
    expect(prompted).toBe(true);
    expect(declined.changed).toBe(false);
    expect(readFileSync(join(f.binDir, "paseo"), "utf8")).toBe("other");

    // Interactive TTY applies safe fixes when confirmed
    f.ctx.promptConfirmFn = () => true;
    const accepted = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: false, includeDaemon: false });
    expect(accepted.changed).toBe(true);
    expect(readlinkSync(join(f.binDir, "paseo"))).toBe(join(f.optDir, "current", "paseo-tp"));
    expect(formatMigrateText(accepted)).toContain("Applied fixes:");
  });

  test("handles Windows .cmd shims, Scoop/npm shadowing, Startup folder, and scheduled tasks", async () => {
    const f = makeFixture({
      platform: "win32",
      linkBinaries: false,
      commandHandler: (cmd) => {
        if (cmd === "schtasks") {
          return {
            status: 0,
            stdout: '"HostName","TaskName","Task To Run"\r\n"PC","\\PaseoDaemon","C:\\npm\\paseo.cmd daemon run"\r\n',
            stderr: "",
          };
        }
        return { status: 1, stdout: "", stderr: "" };
      },
    });
    const appData = join(f.root, "AppData", "Roaming");
    const startupDir = join(appData, "Microsoft", "Windows", "Start Menu", "Programs", "Startup");
    const scoopShims = join(f.homeDir, "scoop", "shims");
    mkdirSync(startupDir, { recursive: true });
    mkdirSync(scoopShims, { recursive: true });
    f.ctx.env.APPDATA = appData;
    writeFileSync(join(startupDir, "paseo-startup.lnk"), "shortcut");
    writeFileSync(join(scoopShims, "paseo.exe"), "scoop-paseo");
    writeFileSync(join(f.binDir, "paseo.cmd"), "@echo off\r\necho foreign\r\n");

    const report = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    const ids = report.findings.map((i) => i.id);
    expect(ids).toContain("links.foreign_paseo");
    expect(ids).toContain("packages.scoop");
    expect(ids).toContain("service.windows_startup");
    expect(ids).toContain("service.windows_scheduled_task");
    expect(report.changed).toBe(true);
    expect(existsSync(join(f.binDir, "paseo.cmd.pre-tp-migrate.bak"))).toBe(true);
    expect(readFileSync(join(f.binDir, "paseo.cmd"), "utf8")).toContain("REM turbopaseo");
  });

  test("planted-fault check: clean fixture turns dirty on planted faults and returns clean after fix", async () => {
    const f = makeFixture();
    const clean = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });
    expect(clean.counts.blockers).toBe(0);
    expect(clean.counts.warnings).toBe(0);

    // Plant broken config.json and foreign bin/paseo
    writeFileSync(join(f.paseoHome, "config.json"), "{broken");
    rmSync(join(f.binDir, "paseo"));
    writeFileSync(join(f.binDir, "paseo"), "planted-foreign");

    const dirty = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });
    expect(dirty.counts.blockers).toBeGreaterThan(0);
    expect(dirty.findings.map((i) => i.id)).toContain("home.config_error");
    expect(dirty.findings.map((i) => i.id)).toContain("links.foreign_paseo");

    // Repair config.json and apply --fix to restore clean state
    writeFileSync(join(f.paseoHome, "config.json"), "{}");
    const repaired = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(repaired.changed).toBe(true);
    const verified = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });
    expect(verified.counts.blockers).toBe(0);
    expect(verified.counts.warnings).toBe(0);
  });
});
