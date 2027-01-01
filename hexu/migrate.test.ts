import { afterEach, describe, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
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
import { dirname, join } from "node:path";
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
  includeGit?: boolean;
  isInteractive?: boolean;
  commandHandler?: (cmd: string, args: string[]) => CommandResult;
}): Fixture {
  const platform = opts?.platform ?? "linux";
  const win = platform === "win32";
  const root = mkdtempSync(join(tmpdir(), "hexu-migrate-test-"));
  tempRoots.push(root);

  const homeDir = join(root, "home");
  const prefix = join(homeDir, ".local");
  const binDir = join(prefix, "bin");
  const optDir = join(prefix, "opt", "hexu");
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
    const binName = win ? "hexud.exe" : "hexud";
    writeFileSync(join(releaseDir, binName), "#!/bin/sh\necho hexu\n");
    writeFileSync(join(releaseDir, ".hexu-tag"), "v0.23.0-hexu-1\n");
    if (win) {
      writeFileSync(join(optDir, "current"), `${releaseName}\n`);
    } else {
      symlinkSync(releaseName, join(optDir, "current"));
    }
    if (linkBinaries) {
      if (win) {
        const target = join(releaseDir, "hexud.exe");
        writeFileSync(join(binDir, "hexud.cmd"), `@echo off\r\nREM hexu\r\n"${target}" %*\r\n`);
        writeFileSync(join(binDir, "paseo.cmd"), `@echo off\r\nREM hexu\r\n"${target}" %*\r\n`);
      } else {
        symlinkSync(join(optDir, "current", "hexud"), join(binDir, "hexud"));
        symlinkSync(join(optDir, "current", "hexud"), join(binDir, "paseo"));
      }
    }
  }

  writeFileSync(join(binDir, win ? "hexu.exe" : "hexu"), "#!/bin/sh\n");
  writeFileSync(join(paseoHome, "config.json"), JSON.stringify({ daemon: { listen: "127.0.0.1:6767" } }));

  const sysBin = join(root, "sys-bin");
  if (opts?.includeGit !== false) {
    mkdirSync(sysBin, { recursive: true });
    writeFileSync(join(sysBin, win ? "git.exe" : "git"), "#!/bin/sh\n");
  }

  const pathParts: string[] = [
    ...(opts?.extraPathPrefix ?? []),
    ...(opts?.includePrefixOnPath === false ? [] : [binDir]),
    ...(opts?.includeGit !== false ? [sysBin] : []),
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
        USER: "tester",
        PATH: pathParts.join(delim),
        SHELL: "/bin/zsh",
      },
      xdgConfigHome,
      xdgDataHome,
      hexuConfigPath: join(homeDir, ".hexu", "config.json"),
      systemPaths: {
        systemdSystemDirs: [join(root, "etc", "systemd", "system")],
        systemdUserVendorDirs: [
          join(root, "etc", "systemd", "user"),
          join(root, "usr", "lib", "systemd", "user"),
          join(root, "lib", "systemd", "user"),
        ],
        xdgAutostartSystemDirs: [join(root, "etc", "xdg", "autostart")],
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
        cgroupRoot: join(root, "sys", "fs", "cgroup"),
        mountsFile: join(root, "proc", "self", "mountinfo"),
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

describe("hexu migrate", () => {
  test("clean hexu install reports zero blockers and zero warnings", async () => {
    const f = makeFixture();
    const report = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: false, includeDaemon: false });
    expect(report.counts.blockers).toBe(0);
    expect(report.counts.warnings).toBe(0);
    expect(report.actions).toEqual([]);
    expect(report.changed).toBe(false);
    expect(report.path_entries.map((e) => e.name)).toContain("hexud");
    expect(report.path_entries.every((e) => !e.shadows_hexu)).toBe(true);
  });

  test("detects PATH shadowing by npm global and bun global, missing prefix, and duplicate hexu", async () => {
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
    writeFileSync(join(usrBin, "hexu"), "#!/bin/sh\n");

    f.ctx.env.PATH = [npmBin, bunBin, usrBin, f.binDir].join(":");
    const report = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });

    const ids = report.findings.map((item) => item.id);
    expect(ids).toContain("path.shadowed_paseo");
    expect(ids).toContain("path.paseo_bun_present");
    expect(ids).toContain("path.shadowed_hexu");

    const shadowed = report.findings.find((item) => item.id === "path.shadowed_paseo")!;
    expect(shadowed.severity).toBe("blocker");
    expect(shadowed.source).toBe("npm-global");
    expect(shadowed.manual_command).toBe("npm uninstall -g @getpaseo/cli");
    expect(report.path_entries[0].path).toBe(join(npmBin, "paseo"));
    expect(report.path_entries[0].shadows_hexu).toBe(true);
  });

  test("detects missing HEXU_PREFIX/bin on PATH", async () => {
    const f = makeFixture({ includePrefixOnPath: false });
    const report = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });
    expect(report.findings.map((item) => item.id)).toContain("path.missing_prefix_bin");
  });

  test("backs up foreign bin/paseo and bin/hexud, removes broken symlinks, and is idempotent", async () => {
    const f = makeFixture({ linkBinaries: false });
    const paseoLink = join(f.binDir, "paseo");
    const hexudLink = join(f.binDir, "hexud");
    const brokenBun = join(f.binDir, "paseo-bun");

    writeFileSync(paseoLink, "#!/usr/bin/env node\n// legacy paseo\n");
    symlinkSync("/nonexistent/other/hexud", hexudLink);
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
    expect(readlinkSync(paseoLink)).toBe(join(f.optDir, "current", "hexud"));
    expect(readlinkSync(hexudLink)).toBe(join(f.optDir, "current", "hexud"));
    expect(existsSync(`${paseoLink}.pre-hexu-migrate.bak`)).toBe(true);
    expect(readFileSync(`${paseoLink}.pre-hexu-migrate.bak`, "utf8")).toContain("legacy paseo");
    expect(lstatSync(`${hexudLink}.pre-hexu-migrate.bak`).isSymbolicLink()).toBe(true);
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
        if (cmd === "pacman") return { status: 0, stdout: "paseo-bun-bin 0.22.0-1\nhexu 0.23.0-2\n", stderr: "" };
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
    mkdirSync(join(f.ctx.systemPaths.flatpakDirs[0], "ai.hexu.app"), { recursive: true });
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
    expect(ids).toContain("packages.pacman_hexu");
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
    // ai.hexu.app must NOT be flagged as a conflicting Flatpak Paseo app
    expect(report.findings.some((item) => item.path?.includes("ai.hexu.app"))).toBe(false);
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
    const unitFile = join(userDir, "hexu.service");
    const originalUnit = [
      "[Unit]",
      "Description=Paseo Daemon",
      "",
      "[Service]",
      "ExecStart=/usr/bin/node /usr/lib/node_modules/@getpaseo/cli/bin/paseo daemon run --home %h/.paseo",
      "ExecReload=/usr/bin/paseo daemon restart --home %h/.paseo",
      "Restart=on-failure",
      "",
    ].join("\n");
    writeFileSync(unitFile, originalUnit);

    // Also add a system-wide unit and custom hexu config to verify both warnings
    const sysDir = f.ctx.systemPaths.systemdSystemDirs[0];
    mkdirSync(sysDir, { recursive: true });
    const sysUnit = join(sysDir, "paseo.service");
    writeFileSync(sysUnit, "[Service]\nExecStart=/usr/bin/paseo daemon run\n");
    mkdirSync(dirname(f.ctx.hexuConfigPath), { recursive: true });
    writeFileSync(f.ctx.hexuConfigPath, JSON.stringify({ memory: "8G" }));

    const report = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(report.changed).toBe(true);
    expect(report.findings.map((i) => i.id)).toContain("service.stale_systemd_user");
    expect(report.findings.map((i) => i.id)).toContain("service.systemd_system_unit");
    expect(report.findings.map((i) => i.id)).toContain("service.systemd_vs_hexu_config");

    // Backup preserved verbatim, unit updated, daemon-reload called, restart NOT called, system unit untouched
    expect(readFileSync(`${unitFile}.pre-hexu-migrate.bak`, "utf8")).toBe(originalUnit);
    expect(readFileSync(unitFile, "utf8")).toContain("ExecStart=%h/.local/bin/hexud daemon run --home %h/.paseo");
    expect(readFileSync(unitFile, "utf8")).toContain("ExecReload=%h/.local/bin/hexud daemon restart --home %h/.paseo");
    expect(statSync(unitFile).mode & 0o777).toBe(0o600);
    expect(statSync(`${unitFile}.pre-hexu-migrate.bak`).mode & 0o777).toBe(0o600);
    expect(readFileSync(sysUnit, "utf8")).toContain("/usr/bin/paseo");
    expect(f.commandsRun.some((c) => c.cmd === "systemctl" && c.args.includes("daemon-reload"))).toBe(true);
    expect(f.commandsRun.some((c) => c.cmd === "systemctl" && c.args.includes("restart"))).toBe(false);
    expect(report.manual_steps).toContain("systemctl --user restart hexu.service");

    // Re-running is idempotent: no stale systemd user unit reported anymore
    const second = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(second.findings.some((i) => i.id === "service.stale_systemd_user")).toBe(false);
    expect(second.changed).toBe(false);
  });

  test("respects zz-hexu.conf drop-in override pointing to hexud", async () => {
    const f = makeFixture();
    const userDir = join(f.xdgConfigHome, "systemd", "user");
    const dropInDir = join(userDir, "hexu.service.d");
    mkdirSync(dropInDir, { recursive: true });
    writeFileSync(join(userDir, "hexu.service"), "[Service]\nExecStart=/usr/bin/paseo daemon run\n");
    writeFileSync(
      join(dropInDir, "zz-hexu.conf"),
      `[Service]\nExecStart=\nExecStart="/bin/zsh" "-ilc" "exec \\"$$0\\" \\"$$@\\"" "${join(f.binDir, "hexud")}" "daemon" "run" "--home" "${f.paseoHome}"\n`,
    );

    const report = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });
    expect(report.findings.some((i) => i.id === "service.stale_systemd_user")).toBe(false);
  });

  /** A systemd with `paseo.service` in the given state, which records what it is asked to do. */
  function systemdFixture(state: { enabled: string; active: string }, failOn?: string) {
    const calls: string[] = [];
    const f = makeFixture({
      commandHandler: (cmd, args) => {
        if (cmd !== "systemctl") return { status: 1, stdout: "", stderr: "" };
        const call = args.slice(1).join(" ");
        if (args[1] === "show") return { status: 0, stdout: "NeedDaemonReload=no\n", stderr: "" };
        const query = args[1] === "is-enabled" || args[1] === "is-active";
        if (query && args[2] !== "paseo.service") return { status: 1, stdout: "", stderr: "" };
        if (args[1] === "is-enabled") return { status: 0, stdout: `${state.enabled}\n`, stderr: "" };
        if (args[1] === "is-active") return { status: 0, stdout: `${state.active}\n`, stderr: "" };
        calls.push(call);
        return { status: call === failOn ? 1 : 0, stdout: "", stderr: call === failOn ? "no" : "" };
      },
    });
    mkdirSync(f.ctx.systemPaths.systemdRuntime, { recursive: true });
    const userDir = join(f.xdgConfigHome, "systemd", "user");
    mkdirSync(join(userDir, "paseo.service.d"), { recursive: true });
    const unit = "[Unit]\nDescription=Paseo\n\n[Service]\nExecStart=/usr/bin/paseo daemon run --home %h/.paseo\nEnvironment=FOO=1\n";
    writeFileSync(join(userDir, "paseo.service"), unit);
    writeFileSync(join(userDir, "paseo.service.d", "memory.conf"), "[Service]\nMemoryMax=8G\n");
    return { f, calls, userDir, unit };
  }
  const fix = { fix: true, yes: true, dryRun: false, includeDaemon: false };

  test("takes over an enabled paseo.service as hexu.service and keeps the old unit unchanged", async () => {
    const { f, calls, userDir, unit } = systemdFixture({ enabled: "enabled", active: "active" });
    const dry = await runMigrate(f.ctx, { ...fix, dryRun: true });
    expect(dry.actions.map((a) => a.id)).toEqual(["service.take_over_paseo_service"]);
    expect(existsSync(join(userDir, "hexu.service"))).toBe(false);
    expect(calls).toEqual([]);

    const report = await runMigrate(f.ctx, fix);
    expect(report.applied.map((a) => a.id)).toEqual(["service.take_over_paseo_service"]);
    expect(readFileSync(join(userDir, "hexu.service"), "utf8")).toBe([
      "# Created by hexu from paseo.service",
      "[Unit]",
      "Conflicts=paseo.service",
      "After=paseo.service",
      "Description=Paseo",
      "",
      "[Service]",
      "ExecStart=%h/.local/bin/hexud daemon run --home %h/.paseo",
      "Environment=FOO=1",
      "",
      "KillMode=process",
    ].join("\n"));
    expect(statSync(join(userDir, "hexu.service")).mode & 0o777).toBe(0o600);
    expect(readFileSync(join(userDir, "hexu.service.d", "memory.conf"), "utf8")).toBe("[Service]\nMemoryMax=8G\n");
    expect(readFileSync(join(userDir, "paseo.service"), "utf8")).toBe(unit);
    expect(calls).toEqual(["daemon-reload", "disable paseo.service", "enable hexu.service"]);
    // The running daemon is left alone without --include-daemon.
    expect(report.manual_steps).toContain("systemctl --user start hexu.service");

    const again = await runMigrate(f.ctx, fix);
    expect(again.findings.some((i) => i.id === "service.paseo_unit")).toBe(false);
    expect(again.changed).toBe(false);
  });

  test("starts hexu.service in place of a running paseo.service with --include-daemon", async () => {
    const { f, calls } = systemdFixture({ enabled: "enabled", active: "active" });
    await runMigrate(f.ctx, { ...fix, includeDaemon: true });
    expect(calls).toEqual(["daemon-reload", "disable paseo.service", "enable hexu.service", "start hexu.service"]);
  });

  test("leaves hexu.service disabled when paseo.service does not start on login", async () => {
    const { f, calls, userDir } = systemdFixture({ enabled: "disabled", active: "inactive" });
    const report = await runMigrate(f.ctx, fix);
    expect(existsSync(join(userDir, "hexu.service"))).toBe(true);
    expect(calls).toEqual(["daemon-reload"]);
    expect(report.manual_steps).not.toContain("systemctl --user start hexu.service");
  });

  test("restores paseo.service when hexu.service cannot be enabled", async () => {
    const { f, calls, userDir, unit } = systemdFixture({ enabled: "enabled", active: "active" }, "enable hexu.service");
    const report = await runMigrate(f.ctx, fix);
    expect(report.applied).toEqual([]);
    expect(report.skipped.map((a) => a.detail).join()).toContain("enable hexu.service failed");
    expect(existsSync(join(userDir, "hexu.service"))).toBe(false);
    expect(existsSync(join(userDir, "hexu.service.d", "memory.conf"))).toBe(false);
    expect(readFileSync(join(userDir, "paseo.service"), "utf8")).toBe(unit);
    expect(calls.slice(-3)).toEqual(["disable hexu.service", "daemon-reload", "enable paseo.service"]);
  });

  test("rewrites systemd ExecStart across common formats and rejects unsafe compound commands", () => {
    expect(rewriteSystemdExecStart("/usr/bin/paseo daemon run --home %h/.paseo", "%h/.local/bin/hexud")).toBe(
      "%h/.local/bin/hexud daemon run --home %h/.paseo",
    );
    expect(
      rewriteSystemdExecStart(
        '/bin/zsh -ilc "exec %h/.bun/bin/paseo-bun daemon run --home %h/.paseo"',
        "%h/.local/bin/hexud",
      ),
    ).toBe('/bin/zsh -ilc "exec %h/.local/bin/hexud daemon run --home %h/.paseo"');
    expect(
      rewriteSystemdExecStart(
        '"/bin/zsh" "-ilc" "exec \\"$$0\\" \\"$$@\\"" "/home/u/.local/bin/paseo" "daemon" "run" "--home" "/home/u/.paseo"',
        "%h/.local/bin/hexud",
      ),
    ).toBe('"/bin/zsh" "-ilc" "exec \\"$$0\\" \\"$$@\\"" "%h/.local/bin/hexud" "daemon" "run" "--home" "/home/u/.paseo"');
    expect(rewriteSystemdExecStart("/usr/bin/paseo daemon run", "/opt/my 50%/$dir/hexud")).toBe(
      '"/opt/my 50%%/$$dir/hexud" daemon run',
    );
    expect(rewriteSystemdExecStart('/bin/sh -c "exec paseo daemon run"', "/opt/my apps/hexud")).toBeNull();
    expect(rewriteSystemdExecStart('/bin/sh -c "foo && bar"', "%h/.local/bin/hexud")).toBeNull();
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
      "  <key>Program</key><string>/usr/local/bin/node</string>",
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
    expect(readFileSync(`${plistPath}.pre-hexu-migrate.bak`, "utf8")).toBe(originalPlist);
    const updated = readFileSync(plistPath, "utf8");
    expect(updated).toContain(`<string>${join(f.binDir, "hexud")}</string>`);
    expect(updated).not.toContain("/usr/local/bin/node");
    expect(updated).toContain(`<key>Program</key><string>${join(f.binDir, "hexud")}</string>`);
    expect(statSync(plistPath).mode & 0o777).toBe(0o600);
    expect(statSync(`${plistPath}.pre-hexu-migrate.bak`).mode & 0o777).toBe(0o600);
    expect(rewriteLaunchdPlist("<plist><dict></dict></plist>", "/x/hexud")).toBeNull();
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
    expect(formatMigrateText(r1)).toContain("Unavailable on Standard Paseo");
    expect(f1.fixable).toBe(false);

    // With --include-daemon but WITHOUT --yes in non-interactive mode: skipped!
    const r2 = await runMigrate(f.ctx, { fix: true, yes: false, dryRun: false, includeDaemon: true });
    expect(f.daemonSwitched).toBe(false);
    expect(r2.skipped.some((s) => s.id === "daemon.switch_to_hexu" && s.detail?.includes("--yes"))).toBe(true);

    // With --include-daemon AND --yes: switches!
    const r3 = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: true });
    expect(f.daemonSwitched).toBe(true);
    expect(r3.applied.some((a) => a.id === "daemon.switch_to_hexu")).toBe(true);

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
    const unusedUnpack = join(f.xdgDataHome, "hexud", "deadbeef00000001");
    const activeUnpack = join(f.xdgDataHome, "hexud", "deadbeef00000002");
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
    expect(readlinkSync(join(f.binDir, "paseo"))).toBe(join(f.optDir, "current", "hexud"));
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
    expect(existsSync(join(f.binDir, "paseo.cmd.pre-hexu-migrate.bak"))).toBe(true);
    expect(readFileSync(join(f.binDir, "paseo.cmd"), "utf8")).toContain("REM hexu");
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

  test("detects vendor /usr/lib/systemd/user/hexu.service, creates zz-hexu.conf drop-in with backup, respects masking and idempotency", async () => {
    const f = makeFixture({
      commandHandler: (cmd, args) => {
        if (cmd === "systemctl" && args.includes("daemon-reload")) return { status: 0, stdout: "", stderr: "" };
        if (cmd === "systemctl" && args.includes("is-enabled")) return { status: 0, stdout: "enabled\n", stderr: "" };
        if (cmd === "systemctl" && args.includes("is-active")) return { status: 0, stdout: "active\n", stderr: "" };
        return { status: 1, stdout: "", stderr: "" };
      },
    });
    mkdirSync(f.ctx.systemPaths.systemdRuntime, { recursive: true });
    const vendorDir = f.ctx.systemPaths.systemdUserVendorDirs[1]; // /usr/lib/systemd/user
    mkdirSync(vendorDir, { recursive: true });
    const vendorUnit = join(vendorDir, "hexu.service");
    const vendorContent = "[Unit]\nDescription=Vendor Paseo\n\n[Service]\nExecStart=/usr/bin/paseo daemon run --home %h/.paseo\n";
    writeFileSync(vendorUnit, vendorContent);

    // Pre-existing zz-hexu.conf without ExecStart (should be backed up before replacing)
    const dropInDir = join(f.xdgConfigHome, "systemd", "user", "hexu.service.d");
    mkdirSync(dropInDir, { recursive: true });
    const overridePath = join(dropInDir, "zz-hexu.conf");
    writeFileSync(overridePath, "# old comment only\n[Service]\nEnvironment=FOO=1\n");

    const report = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(report.changed).toBe(true);
    const finding = report.findings.find((i) => i.id === "service.stale_systemd_vendor_user")!;
    expect(finding).toBeDefined();
    expect(finding.severity).toBe("blocker");
    expect(finding.fixable).toBe(true);

    // Vendor unit must NEVER be modified!
    expect(readFileSync(vendorUnit, "utf8")).toBe(vendorContent);
    // Existing zz-hexu.conf backed up and replaced with ExecStart= reset + rewritten ExecStart
    expect(readFileSync(`${overridePath}.pre-hexu-migrate.bak`, "utf8")).toContain("Environment=FOO=1");
    const dropIn = readFileSync(overridePath, "utf8");
    expect(dropIn).toContain("ExecStart=\nExecStart=%h/.local/bin/hexud daemon run --home %h/.paseo");
    expect(f.commandsRun.some((c) => c.cmd === "systemctl" && c.args.includes("daemon-reload"))).toBe(true);
    expect(f.commandsRun.some((c) => c.cmd === "systemctl" && c.args.includes("restart"))).toBe(false);

    // Idempotent second run
    const second = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(second.findings.some((i) => i.id === "service.stale_systemd_vendor_user")).toBe(false);
    expect(second.changed).toBe(false);

    // Masked vendor unit in ~/.config/systemd/user/hexu.service -> /dev/null is skipped
    rmSync(overridePath, { force: true });
    symlinkSync("/dev/null", join(f.xdgConfigHome, "systemd", "user", "hexu.service"));
    const masked = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });
    expect(masked.findings.some((i) => i.id === "service.stale_systemd_vendor_user")).toBe(false);
  });

  test("reports failed, disabled, conflicting enabled systemd user units, linger disabled, and missing AssertPathIsMountPoint", async () => {
    let hexuEnabled = false;
    const f = makeFixture({
      commandHandler: (cmd, args) => {
        if (cmd === "systemctl" && args[1] === "is-enabled" && args[2] === "hexu.service") {
          return { status: hexuEnabled ? 0 : 1, stdout: hexuEnabled ? "enabled\n" : "disabled\n", stderr: "" };
        }
        if (cmd === "systemctl" && args[1] === "is-active" && args[2] === "hexu.service") {
          return { status: 3, stdout: "failed\n", stderr: "" };
        }
        if (cmd === "systemctl" && args[1] === "is-enabled" && args[2] === "paseo-bun.service") {
          return { status: 0, stdout: "enabled\n", stderr: "" };
        }
        if (cmd === "systemctl" && args[1] === "is-active" && args[2] === "paseo-bun.service") {
          return { status: 0, stdout: "active\n", stderr: "" };
        }
        if (cmd === "loginctl" && args[0] === "show-user") {
          return { status: 0, stdout: "no\n", stderr: "" };
        }
        return { status: 1, stdout: "", stderr: "" };
      },
    });
    mkdirSync(f.ctx.systemPaths.systemdRuntime, { recursive: true });
    const userDir = join(f.xdgConfigHome, "systemd", "user");
    mkdirSync(userDir, { recursive: true });

    const unmountedDir = join(f.root, "mnt", "paseo-xfs");
    mkdirSync(unmountedDir, { recursive: true });
    const missingMount = join(f.root, "mnt", "missing-vol");
    mkdirSync(join(f.root, "proc", "self"), { recursive: true });
    writeFileSync(f.ctx.systemPaths.mountsFile, "22 1 0:21 / / rw,relatime - ext4 /dev/sda1 rw\n");

    writeFileSync(
      join(userDir, "hexu.service"),
      [
        "[Unit]",
        `AssertPathIsMountPoint=${unmountedDir}`,
        `AssertPathIsMountPoint=${missingMount}`,
        "[Service]",
        "ExecStart=%h/.local/bin/hexud daemon run --home %h/.paseo",
      ].join("\n"),
    );

    // Single disabled & failed unit
    const single = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });
    const singleIds = single.findings.map((i) => i.id);
    expect(singleIds).toContain("service.systemd_unit_failed");
    expect(singleIds).toContain("service.systemd_unit_disabled");
    // A unit that does not start on login needs no linger.
    expect(singleIds).not.toContain("service.systemd_linger_disabled");
    expect(singleIds).toContain("service.systemd_mount_missing");
    expect(singleIds).toContain("service.systemd_mount_not_mounted");
    const failedFinding = single.findings.find((i) => i.id === "service.systemd_unit_failed")!;
    expect(failedFinding.manual_command).toContain("journalctl --user -u hexu.service");

    // One enabled unit beside a disabled one is no conflict.
    writeFileSync(
      join(userDir, "paseo-bun.service"),
      "[Service]\nExecStart=%h/.local/bin/hexud daemon run --home %h/.paseo\n",
    );
    const beside = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });
    expect(beside.findings.some((i) => i.id === "service.conflicting_systemd_units")).toBe(false);
    expect(beside.findings.find((i) => i.id === "service.systemd_linger_disabled")!.manual_command).toBe(
      "loginctl enable-linger tester",
    );

    hexuEnabled = true;
    const conflict = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });
    const conflictFinding = conflict.findings.find((i) => i.id === "service.conflicting_systemd_units")!;
    expect(conflictFinding).toBeDefined();
    expect(conflictFinding.summary).toContain("hexu.service, paseo-bun.service");
    expect(conflictFinding.manual_command).toBe("systemctl --user disable paseo-bun.service");
  });

  test("offers opt-in --install-service when no user unit exists, never overwrites existing unit, never starts without --include-daemon", async () => {
    const f = makeFixture({
      commandHandler: (cmd, args) => {
        if (cmd === "systemctl" && args.includes("show-environment")) {
          return { status: 0, stdout: "PATH=/opt/tools::.:/usr/bin:/opt/tools\nTOKEN=private\n", stderr: "" };
        }
        if (cmd === "systemctl" && args.includes("daemon-reload")) return { status: 0, stdout: "", stderr: "" };
        if (cmd === "systemctl" && args.includes("enable")) return { status: 0, stdout: "", stderr: "" };
        if (cmd === "systemctl" && args.includes("start")) return { status: 0, stdout: "", stderr: "" };
        return { status: 1, stdout: "", stderr: "" };
      },
    });
    mkdirSync(f.ctx.systemPaths.systemdRuntime, { recursive: true });
    const unitPath = join(f.xdgConfigHome, "systemd", "user", "hexu.service");

    // Without --install-service: info finding only, NOT fixable, nothing created
    const infoOnly = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    const infoFinding = infoOnly.findings.find((i) => i.id === "service.no_systemd_user_unit")!;
    expect(infoFinding).toBeDefined();
    expect(infoFinding.severity).toBe("info");
    expect(infoFinding.fixable).toBe(false);
    expect(existsSync(unitPath)).toBe(false);

    // With --install-service --fix --yes (no --include-daemon): creates + reloads + enables, NEVER starts!
    const installed = await runMigrate(f.ctx, {
      fix: true,
      yes: true,
      dryRun: false,
      includeDaemon: false,
      installService: true,
    });
    expect(installed.changed).toBe(true);
    expect(installed.install_service).toBe(true);
    expect(existsSync(unitPath)).toBe(true);
    const unitContent = readFileSync(unitPath, "utf8");
    expect(unitContent).toContain(`Environment="PATH=${f.binDir}:/opt/tools:/usr/bin:/usr/local/bin:/bin"`);
    expect(unitContent).not.toContain("TOKEN");
    expect(unitContent).toStartWith("# Created by hexu\n[Unit]\n");
    expect(unitContent).toContain("Conflicts=paseo.service\nAfter=paseo.service network-online.target\n");
    expect(statSync(unitPath).mode & 0o777).toBe(0o600);
    expect(unitContent).toContain("ExecStart=%h/.local/bin/hexud daemon run --home %h/.paseo");
    expect(f.commandsRun.some((c) => c.cmd === "systemctl" && c.args.includes("daemon-reload"))).toBe(true);
    expect(f.commandsRun.some((c) => c.cmd === "systemctl" && c.args.includes("enable"))).toBe(true);
    expect(f.commandsRun.some((c) => c.cmd === "systemctl" && c.args.includes("start"))).toBe(false);

    // Re-running with --install-service refuses to overwrite existing unit and is idempotent
    writeFileSync(unitPath, `${unitContent}# user customization\n`);
    const again = await runMigrate(f.ctx, {
      fix: true,
      yes: true,
      dryRun: false,
      includeDaemon: false,
      installService: true,
    });
    expect(again.changed).toBe(false);
    expect(again.findings.some((i) => i.id === "service.no_systemd_user_unit")).toBe(false);
    expect(readFileSync(unitPath, "utf8")).toContain("# user customization");
  });

  test("audits stale sockets, orphaned Paseo processes, PASEO_HOME writability, worktrees.root, legacy ~/.paseo-bun, git/cgroup/bwrap/glibc, autostart, hexu.desktop, agent configs, and crontab", async () => {
    const f = makeFixture({
      includeGit: false,
      commandHandler: (cmd, args) => {
        if (cmd === "ldd" && args[0] === "--version") {
          return { status: 0, stdout: "ldd (GNU libc) 2.27\n", stderr: "" };
        }
        if (cmd === "crontab" && args[0] === "-l") {
          return { status: 0, stdout: "@reboot /home/u/.bun/bin/paseo-bun daemon start\n", stderr: "" };
        }
        return { status: 1, stdout: "", stderr: "" };
      },
    });

    // Stale sockets in home and XDG_RUNTIME_DIR
    const homeSock = join(f.paseoHome, "daemon.sock");
    const runtimeDir = join(f.root, "run-user");
    mkdirSync(runtimeDir, { recursive: true });
    f.ctx.env.XDG_RUNTIME_DIR = runtimeDir;
    const runtimeSock = join(runtimeDir, "paseo-ipc.sock");
    writeFileSync(homeSock, "");
    writeFileSync(runtimeSock, "");

    // Orphaned Paseo worker in /proc
    mkdirSync(join(f.ctx.systemPaths.procRoot, "7777"), { recursive: true });
    f.ctx.processExecutableFn = (pid) => (pid === 7777 ? "/opt/old/paseo-worker" : null);
    f.ctx.processCmdlineFn = (pid) => (pid === 7777 ? "/opt/old/paseo-worker --home /tmp/x" : null);

    // Unwritable daemon.db, missing worktrees.root, legacy ~/.paseo-bun
    const dbPath = join(f.paseoHome, "daemon.db");
    writeFileSync(dbPath, "");
    chmodSync(dbPath, 0o400);
    const missingWorktrees = join(f.root, "missing-worktrees");
    writeFileSync(
      join(f.paseoHome, "config.json"),
      JSON.stringify({ daemon: { listen: "127.0.0.1:6767" }, worktrees: { root: missingWorktrees } }),
    );
    mkdirSync(join(f.homeDir, ".paseo-bun"), { recursive: true });

    // hexu-ui installed with stale hexu.desktop Exec=
    writeFileSync(join(f.releaseDir, "hexu-ui"), "#!/bin/sh\n");
    writeFileSync(
      join(f.releaseDir, "hexu.desktop"),
      "[Desktop Entry]\nName=hexu\nExec=/placeholder\nIcon=/placeholder\n",
    );
    symlinkSync(join(f.optDir, "current", "hexu-ui"), join(f.binDir, "hexu-ui"));
    const desktopDir = join(f.prefix, "share", "applications");
    mkdirSync(desktopDir, { recursive: true });
    const hexuUiDesktop = join(desktopDir, "hexu.desktop");
    writeFileSync(hexuUiDesktop, "[Desktop Entry]\nName=hexu\nExec=/opt/old/hexu-ui\n");

    // XDG autostart entries (user + system)
    const userAutostart = join(f.xdgConfigHome, "autostart");
    const sysAutostart = f.ctx.systemPaths.xdgAutostartSystemDirs[0];
    mkdirSync(userAutostart, { recursive: true });
    mkdirSync(sysAutostart, { recursive: true });
    const userAutoFile = join(userAutostart, "paseo-bun.desktop");
    writeFileSync(userAutoFile, "[Desktop Entry]\nName=Paseo Bun\nExec=/home/u/.bun/bin/paseo-bun\n");
    writeFileSync(join(sysAutostart, "paseo.desktop"), "[Desktop Entry]\nName=Paseo\nExec=/usr/bin/paseo\n");

    // Agent/editor MCP config & crontab binary on PATH
    const cronBin = join(f.root, "cron-bin");
    mkdirSync(cronBin, { recursive: true });
    writeFileSync(join(cronBin, "crontab"), "#!/bin/sh\n");
    f.ctx.env.PATH = `${f.binDir}:${cronBin}`;
    const claudeCfg = join(f.homeDir, ".claude.json");
    writeFileSync(claudeCfg, JSON.stringify({ mcpServers: { paseo: { command: "/usr/bin/paseo" } } }));

    const report = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    const ids = report.findings.map((i) => i.id);

    expect(ids).toContain("daemon.stale_socket");
    expect(ids).toContain("daemon.orphaned_processes");
    expect(ids).toContain("home.ownership_or_permissions");
    expect(ids).toContain("home.worktrees_root_missing");
    expect(ids).toContain("home.legacy_paseo_bun_home");
    expect(ids).toContain("environment.missing_git");
    expect(ids).toContain("environment.cgroup_v2_unavailable");
    expect(ids).toContain("environment.missing_sandbox_tools");
    expect(ids).toContain("environment.glibc_too_old");
    expect(ids).toContain("service.xdg_autostart_paseo");
    expect(ids).toContain("service.xdg_autostart_system");
    expect(ids).toContain("links.stale_hexu_ui");
    expect(ids).toContain("environment.agent_config_old_paseo");
    expect(ids).toContain("service.crontab_old_paseo");

    // Safe fixes applied: stale sockets removed, user autostart disabled with backup, hexu.desktop refreshed with backup
    expect(existsSync(homeSock)).toBe(false);
    expect(existsSync(runtimeSock)).toBe(false);
    expect(existsSync(`${userAutoFile}.pre-hexu-migrate.bak`)).toBe(true);
    expect(readFileSync(userAutoFile, "utf8")).toContain("Hidden=true");
    expect(existsSync(`${hexuUiDesktop}.pre-hexu-migrate.bak`)).toBe(true);
    expect(readFileSync(hexuUiDesktop, "utf8")).toContain(join(f.binDir, "hexu-ui"));
    // Agent config was NOT modified
    expect(readFileSync(claudeCfg, "utf8")).toContain("/usr/bin/paseo");

    // Restore db mode so afterEach cleanup succeeds cleanly
    chmodSync(dbPath, 0o600);
  });

  test("systemd user unit install and migration enforce KillMode=process and ExecReload", async () => {
    const f = makeFixture({
      commandHandler: (cmd, args) => {
        if (cmd === "systemctl" && args.includes("show-environment")) return { status: 0, stdout: "HOME=/tmp\n", stderr: "" };
        if (cmd === "systemctl" && args.includes("daemon-reload")) return { status: 0, stdout: "", stderr: "" };
        if (cmd === "systemctl" && args.includes("enable")) return { status: 0, stdout: "", stderr: "" };
        return { status: 1, stdout: "", stderr: "" };
      },
    });
    mkdirSync(f.ctx.systemPaths.systemdRuntime, { recursive: true });

    // 1. Fresh --install-service includes KillMode=process and ExecReload=.
    const installReport = await runMigrate(f.ctx, {
      fix: true,
      yes: true,
      dryRun: false,
      includeDaemon: false,
      installService: true,
    });
    const unitPath = join(f.xdgConfigHome, "systemd", "user", "hexu.service");
    const installed = readFileSync(unitPath, "utf8");
    expect(installed).toContain("KillMode=process");
    expect(installed).toContain("ExecReload=");
    expect(installReport.findings.some((i) => i.id === "service.systemd_kill_mode")).toBe(false);

    // 2. Existing user unit without KillMode=process is detected and fixed reversibly.
    writeFileSync(
      unitPath,
      `[Unit]\nDescription=Paseo\n\n[Service]\nType=exec\nExecStart=${join(f.binDir, "hexud")} daemon run --home %h/.paseo\n`,
    );
    const check = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });
    expect(check.findings.some((i) => i.id === "service.systemd_kill_mode")).toBe(true);

    const fixed = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(fixed.applied.some((a) => a.id.startsWith("service.killmode_systemd_"))).toBe(true);
    expect(readFileSync(unitPath, "utf8")).toContain("KillMode=process");

    // 3. Re-running migrate is clean (idempotent).
    const after = await runMigrate(f.ctx, { fix: false, yes: false, dryRun: true, includeDaemon: false });
    expect(after.findings.some((i) => i.id === "service.systemd_kill_mode")).toBe(false);
  });

  test("creates hexu.desktop from the release and leaves other entries alone", async () => {
    const f = makeFixture();
    const desktopDir = join(f.prefix, "share", "applications");
    mkdirSync(desktopDir, { recursive: true });
    writeFileSync(join(f.releaseDir, "hexu-ui"), "#!/bin/sh\n");
    writeFileSync(join(f.releaseDir, "hexu.desktop"), "[Desktop Entry]\nName=hexu\nExec=hexu-ui\nIcon=hexu\n");
    symlinkSync(join(f.optDir, "current", "hexu-ui"), join(f.binDir, "hexu-ui"));
    const custom = join(desktopDir, "hexu-ui.desktop");
    writeFileSync(custom, "[Desktop Entry]\nName=Custom\nExec=/opt/custom/hexu-ui\n");

    // XDG autostart hexu.desktop is not flagged as a Paseo autostart
    const userAutostart = join(f.xdgConfigHome, "autostart");
    mkdirSync(userAutostart, { recursive: true });
    writeFileSync(join(userAutostart, "hexu.desktop"), "[Desktop Entry]\nName=hexu\nExec=hexu-ui\n");

    const report = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(report.findings.some((i) => i.id === "links.stale_hexu_ui")).toBe(true);
    expect(report.findings.some((i) => i.id === "service.xdg_autostart_paseo")).toBe(false);
    const written = readFileSync(join(desktopDir, "hexu.desktop"), "utf8");
    expect(written).toContain("Name=hexu");
    expect(written).toContain(`Exec="${join(f.binDir, "hexu-ui")}"`);
    expect(written).toContain("X-hexu-Managed=true");
    expect(readFileSync(custom, "utf8")).toContain("Name=Custom");

    // Re-running migrate is clean (idempotent)
    const after = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(after.findings.some((i) => i.id === "links.stale_hexu_ui")).toBe(false);
  });

  test("hexu CLI linkUi and removeUi manage hexu.desktop and preserve other entries", () => {
    const f = makeFixture();
    const hexuEntry = join(import.meta.dir, "index.ts");
    const runHexu = (...args: string[]) =>
      spawnSync(process.execPath, [hexuEntry, ...args], {
        env: {
          ...process.env,
          HOME: f.homeDir,
          XDG_CONFIG_HOME: f.xdgConfigHome,
          HEXU_PREFIX: f.prefix,
          PASEO_HOME: f.paseoHome,
          HEXU_GITHUB: "http://127.0.0.1:9",
        },
        encoding: "utf8",
      });

    const release = join(f.optDir, "paseo-0.23.0-porffor-linux-x64-a");
    mkdirSync(release, { recursive: true });
    writeFileSync(join(release, ".hexu-tag"), "v0.23.0-a\n");
    writeFileSync(join(release, "hexud"), "#!/bin/sh\necho ok\n");
    writeFileSync(join(release, "hexu-ui"), "#!/bin/sh\necho ui\n");
    writeFileSync(join(release, "hexu.desktop"), "[Desktop Entry]\nName=hexu\nExec=hexu-ui\nIcon=hexu\n");
    writeFileSync(join(release, "hexu.png"), "png");

    const desktopDir = join(f.prefix, "share", "applications");
    mkdirSync(desktopDir, { recursive: true });
    const managed = join(desktopDir, "hexu.desktop");
    const other = join(desktopDir, "hexu-ui.desktop");
    const custom = "[Desktop Entry]\nName=Custom\nExec=/opt/custom/hexu-ui\n";
    writeFileSync(other, custom);

    // Switching via `hexu rollback` invokes activateRelease -> linkUi
    expect(runHexu("rollback", "v0.23.0-a").status).toBe(0);
    const written = readFileSync(managed, "utf8");
    expect(written).toContain("Name=hexu");
    expect(written).toContain("X-hexu-Managed=true");
    expect(readFileSync(other, "utf8")).toBe(custom);

    expect(runHexu("remove").status).toBe(0);
    expect(existsSync(managed)).toBe(false);
    expect(readFileSync(other, "utf8")).toBe(custom);
  });

  test("seeds bundled plugins during hexu migrate --fix on an unmigrated existing Paseo home", async () => {
    const f = makeFixture();
    const bundledDir = join(f.releaseDir, "plugins", "paseo-alias");
    mkdirSync(bundledDir, { recursive: true });
    writeFileSync(join(bundledDir, "paseo-plugin.json"), JSON.stringify({ id: "paseo-alias", name: "paseo-alias" }) + "\n");
    writeFileSync(join(bundledDir, "index.server.ts"), "export default { version: 1 };\n");
    writeFileSync(join(f.paseoHome, "paseo.db"), "sqlite-bytes");
    const origConfig = readFileSync(join(f.paseoHome, "config.json"));

    const dry = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: true, includeDaemon: false });
    expect(dry.findings.some((item) => item.id === "plugins.bundled_unseeded")).toBe(true);
    expect(dry.actions.some((item) => item.id === "plugins.sync_bundled")).toBe(true);
    expect(dry.applied).toEqual([]);
    expect(Buffer.compare(readFileSync(join(f.paseoHome, "config.json")), origConfig)).toBe(0);
    expect(existsSync(join(f.paseoHome, "plugins"))).toBe(false);

    const applied = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(applied.changed).toBe(true);
    expect(applied.applied.some((item) => item.id === "plugins.sync_bundled")).toBe(true);
    expect(existsSync(join(f.paseoHome, "plugins", "paseo-alias", ".hexu-bundled"))).toBe(true);
    expect(existsSync(join(f.paseoHome, "plugins", ".hexu-seeded.json"))).toBe(true);
    const updatedCfg = JSON.parse(readFileSync(join(f.paseoHome, "config.json"), "utf8"));
    expect(updatedCfg.daemon.listen).toBe("127.0.0.1:6767");
    expect(updatedCfg.plugins["paseo-alias"]).toBeDefined();

    // Re-running is idempotent once seeded.
    const repeat = await runMigrate(f.ctx, { fix: true, yes: true, dryRun: false, includeDaemon: false });
    expect(repeat.findings.some((item) => item.id === "plugins.bundled_unseeded")).toBe(false);
    expect(repeat.applied).toEqual([]);
    expect(repeat.changed).toBe(false);
  });
});
