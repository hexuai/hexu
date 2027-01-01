// Inspects an existing Paseo, Paseo Bun, or older hexu setup for conflicts and offers safe fixes.
// Only the Rust CLI (src/hexu) migrates from TurboPaseo.
import { STANDARD_PASEO_NOTICE } from "../native/hexu-ui/standard-paseo.ts";
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  readlinkSync,
  realpathSync,
  renameSync,
  rmSync,
  statSync,
  symlinkSync,
} from "node:fs";
import { homedir, uptime } from "node:os";
import { basename, dirname, join, resolve, sep } from "node:path";
import { note, outputFormat, result, warn } from "./cli.ts";
import { observeDaemon, restart } from "./daemon.ts";
import { daemonConfig, listenOwnership, processExecutable } from "./diagnostics.ts";
import { fail } from "./errors.ts";
import { replaceFile, replaceLink } from "./files.ts";
import {
  detectSortieBinary,
  hasBundledPlugins,
  isUnmigratedExistingPaseoHome,
  syncBundledPlugins,
} from "./plugins.ts";
import { CONFIG, read } from "./settings.ts";
import { HEXU_UNIT, PASEO_UNIT } from "./status.ts";

export type Severity = "blocker" | "warning" | "info";
export type Category =
  | "packages"
  | "path"
  | "links"
  | "shell"
  | "daemon"
  | "service"
  | "home"
  | "plugins"
  | "environment"
  | "cleanup";

export interface PathBinary {
  name: string;
  path: string;
  dir_index: number;
  kind: string;
  target: string | null;
  shadows_hexu: boolean;
}

export interface MigrationFinding {
  id: string;
  category: Category;
  severity: Severity;
  summary: string;
  detail: string;
  path: string | null;
  source: string | null;
  fixable: boolean;
  action_id: string | null;
  manual_command: string | null;
}

export interface MigrationAction {
  id: string;
  finding_id: string;
  kind: string;
  summary: string;
  path: string | null;
  backup_path: string | null;
  interrupts_daemon: boolean;
  reversible: boolean;
}

export interface MigrationOutcome {
  id: string;
  summary: string;
  path: string | null;
  backup_path: string | null;
  detail: string | null;
}

export interface MigrateReport {
  prefix: string;
  home: string;
  dry_run: boolean;
  fix_requested: boolean;
  include_daemon: boolean;
  install_service: boolean;
  changed: boolean;
  counts: {
    blockers: number;
    warnings: number;
    info: number;
    fixable: number;
  };
  path_entries: PathBinary[];
  findings: MigrationFinding[];
  actions: MigrationAction[];
  applied: MigrationOutcome[];
  skipped: MigrationOutcome[];
  manual_steps: string[];
}

export interface CommandResult {
  status: number | null;
  stdout: string;
  stderr: string;
}

export interface MigrateOptions {
  fix: boolean;
  yes: boolean;
  dryRun: boolean;
  includeDaemon: boolean;
  installService?: boolean;
}

export interface MigrateContext {
  platform: string;
  homeDir: string;
  prefix: string;
  paseoHome: string;
  env: Record<string, string | undefined>;
  xdgConfigHome: string;
  xdgDataHome: string;
  hexuConfigPath: string;
  systemPaths: {
    systemdSystemDirs: string[];
    systemdUserVendorDirs: string[];
    xdgAutostartSystemDirs: string[];
    launchdSystemDirs: string[];
    homebrewRoots: string[];
    nixProfileBins: string[];
    flatpakDirs: string[];
    globalNpmRoots: string[];
    desktopAppDirs: string[];
    procRoot: string;
    pacmanDb: string;
    dpkgStatus: string;
    rpmDbs: string[];
    systemdRuntime: string;
    cgroupRoot: string;
    mountsFile: string;
  };
  probeSystemPackages: boolean;
  runCommand: (cmd: string, args: string[]) => CommandResult;
  observeDaemonFn: (binary: string, homeFlags: string[]) => ReturnType<typeof observeDaemon>;
  listenOwnershipFn: (endpoint: string, pid: number | null, worker: number | null) => string;
  processExecutableFn: (pid: number) => string | null;
  processCmdlineFn: (pid: number) => string | null;
  isPidRunningFn: (pid: number) => boolean;
  currentBootIdFn: () => string | null;
  uptimeSecFn: () => number;
  promptConfirmFn: (question: string) => boolean | Promise<boolean>;
  isInteractive: boolean;
  uid?: number;
  switchDaemonFn?: (binary: string, homeFlags: string[]) => void;
  withLock?: <T>(fn: () => T) => T;
}

const WIN_SHIM_MARKER = "REM hexu";
const UI_MARKER = "X-hexu-Managed=true";
const BACKUP_SUFFIX = ".pre-hexu-migrate.bak";
const SYSTEMD_OVERRIDE_FILE = "zz-hexu.conf";
const PASEO_WORKER_NAMES = ["paseo-daemon", "paseo-worker", "paseo-terminal-worker", "paseo-speech-worker"];
const HOME_DATA_MARKERS = ["paseo.db", "daemon.sqlite", "agents", "projects", "workspaces"];
const SERVER_PLUGIN_ENTRIES = ["index.server.ts", "index.server.tsx", "index.server.js", "index.server.mjs"];
const SHELL_RC_FILES = [".bashrc", ".bash_profile", ".zshrc", ".zprofile", ".profile", ".config/fish/config.fish"];
const PACMAN_PACKAGES = [
  "paseo",
  "paseo-bin",
  "paseo-git",
  "paseo-bun",
  "paseo-bun-bin",
  "paseo-bun-git",
  "hexu",
  "hexu-bin",
  "hexu-git",
];
const DEB_RPM_PACKAGES = ["paseo", "paseo-bun", "hexu"];
const BREW_NAMES = ["paseo", "paseo-bun", "hexu"];

interface InternalAction extends MigrationAction {
  apply: () => { backupPath: string | null; detail: string | null };
}

interface PidLockRecord {
  pid: number;
  startedAt: string;
  listen: string | null;
  desktopManaged?: boolean;
  bootId?: string;
}

function defaultRunCommand(cmd: string, args: string[]): CommandResult {
  const run = spawnSync(cmd, args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
  return {
    status: run.status,
    stdout: typeof run.stdout === "string" ? run.stdout : "",
    stderr: typeof run.stderr === "string" ? run.stderr : "",
  };
}

function defaultIsPidRunning(pid: number): boolean {
  if (!(pid > 0)) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return (error as { code?: string }).code === "EPERM";
  }
}

function defaultProcessCmdline(pid: number, procRoot = "/proc"): string | null {
  if (process.platform === "linux") {
    try {
      const raw = readFileSync(join(procRoot, String(pid), "cmdline"));
      const parts = raw
        .toString("utf8")
        .split("\0")
        .filter((part) => part.length > 0);
      return parts.length > 0 ? parts.join(" ") : null;
    } catch {
      return null;
    }
  }
  if (process.platform === "darwin") {
    const out = defaultRunCommand("ps", ["-p", String(pid), "-o", "args="]).stdout.trim();
    return out || null;
  }
  return null;
}

function defaultBootId(procRoot = "/proc"): string | null {
  if (process.platform !== "linux") return null;
  const text = read(join(procRoot, "sys", "kernel", "random", "boot_id"));
  return text ? text.trim() || null : null;
}

async function defaultPromptConfirm(question: string): Promise<boolean> {
  process.stderr.write(question);
  return await new Promise<boolean>((resolveAnswer) => {
    let buffer = "";
    const cleanup = () => {
      process.stdin.removeListener("data", onData);
      process.stdin.removeListener("end", onEnd);
      process.stdin.removeListener("error", onEnd);
      process.stdin.pause();
    };
    const finish = (line: string) => {
      cleanup();
      const answer = line.trim().toLowerCase();
      resolveAnswer(answer === "y" || answer === "yes");
    };
    const onData = (chunk: Buffer | string) => {
      buffer += typeof chunk === "string" ? chunk : chunk.toString("utf8");
      const nl = buffer.indexOf("\n");
      if (nl >= 0) finish(buffer.slice(0, nl));
    };
    const onEnd = () => finish(buffer);
    process.stdin.on("data", onData);
    process.stdin.once("end", onEnd);
    process.stdin.once("error", onEnd);
    process.stdin.resume();
  });
}

export function defaultMigrateContext(prefix: string, paseoHome: string): MigrateContext {
  const homeDir = homedir();
  const xdgConfigHome = process.env.XDG_CONFIG_HOME || join(homeDir, ".config");
  const xdgDataHome = process.env.XDG_DATA_HOME || join(homeDir, ".local", "share");
  const env: Record<string, string | undefined> = { ...process.env };
  const isInteractive = Boolean(process.stdin.isTTY && process.stdout.isTTY) && outputFormat() === "text";
  return {
    platform: process.platform,
    homeDir,
    prefix,
    paseoHome,
    env,
    xdgConfigHome,
    xdgDataHome,
    hexuConfigPath: CONFIG,
    systemPaths: {
      systemdSystemDirs: ["/etc/systemd/system", "/usr/lib/systemd/system", "/lib/systemd/system"],
      systemdUserVendorDirs: ["/etc/systemd/user", "/usr/lib/systemd/user", "/lib/systemd/user"],
      xdgAutostartSystemDirs: ["/etc/xdg/autostart"],
      launchdSystemDirs: ["/Library/LaunchAgents", "/Library/LaunchDaemons"],
      homebrewRoots: ["/opt/homebrew", "/usr/local", "/home/linuxbrew/.linuxbrew"],
      nixProfileBins: [
        join(homeDir, ".nix-profile", "bin"),
        "/nix/var/nix/profiles/default/bin",
        join(homeDir, ".local", "state", "nix", "profiles", "profile", "bin"),
      ],
      flatpakDirs: [
        join(homeDir, ".local", "share", "flatpak", "app"),
        "/var/lib/flatpak/app",
      ],
      globalNpmRoots: [
        ...(env.NPM_CONFIG_PREFIX ? [join(env.NPM_CONFIG_PREFIX, "lib", "node_modules"), join(env.NPM_CONFIG_PREFIX, "node_modules")] : []),
        join(homeDir, ".npm-global", "lib", "node_modules"),
        "/usr/local/lib/node_modules",
        "/usr/lib/node_modules",
        ...(env.APPDATA ? [join(env.APPDATA, "npm", "node_modules")] : []),
      ],
      desktopAppDirs: [
        "/Applications",
        join(homeDir, "Applications"),
        join(xdgDataHome, "applications"),
        "/usr/share/applications",
      ],
      procRoot: "/proc",
      pacmanDb: "/var/lib/pacman",
      dpkgStatus: "/var/lib/dpkg/status",
      rpmDbs: ["/var/lib/rpm", "/usr/lib/sysimage/rpm"],
      systemdRuntime: "/run/systemd/system",
      cgroupRoot: "/sys/fs/cgroup",
      mountsFile: "/proc/self/mountinfo",
    },
    probeSystemPackages: true,
    runCommand: defaultRunCommand,
    observeDaemonFn: observeDaemon,
    listenOwnershipFn: listenOwnership,
    processExecutableFn: processExecutable,
    processCmdlineFn: (pid) => defaultProcessCmdline(pid, "/proc"),
    isPidRunningFn: defaultIsPidRunning,
    currentBootIdFn: () => defaultBootId("/proc"),
    uptimeSecFn: uptime,
    promptConfirmFn: defaultPromptConfirm,
    isInteractive,
    uid: process.getuid?.(),
    switchDaemonFn: (binary, homeFlags) => {
      restart(binary, homeFlags, () => {});
    },
  };
}

function isWin(ctx: MigrateContext): boolean {
  return ctx.platform === "win32";
}

function exeSuffix(ctx: MigrateContext): string {
  return isWin(ctx) ? ".exe" : "";
}

function pathDelimiter(ctx: MigrateContext): string {
  return isWin(ctx) ? ";" : ":";
}

function safeLstat(path: string) {
  try {
    return lstatSync(path);
  } catch {
    return undefined;
  }
}

function safeStat(path: string) {
  try {
    return statSync(path);
  } catch {
    return undefined;
  }
}

function safeReadlink(path: string): string | undefined {
  try {
    const info = lstatSync(path);
    return info.isSymbolicLink() ? readlinkSync(path) : undefined;
  } catch {
    return undefined;
  }
}

function safeRealpath(path: string): string | undefined {
  try {
    return realpathSync(path);
  } catch {
    return undefined;
  }
}

function safeReaddir(path: string): string[] {
  try {
    return readdirSync(path);
  } catch {
    return [];
  }
}

function isUnder(root: string, candidate: string): boolean {
  const normRoot = resolve(root);
  const normCandidate = resolve(candidate);
  return normCandidate === normRoot || normCandidate.startsWith(normRoot + sep) || normCandidate.startsWith(normRoot + "/");
}

function samePath(a: string, b: string, win: boolean): boolean {
  const ra = safeRealpath(a) ?? resolve(a);
  const rb = safeRealpath(b) ?? resolve(b);
  return win ? ra.toLowerCase() === rb.toLowerCase() : ra === rb;
}

function isUserWritablePath(targetPath: string, ctx: MigrateContext): boolean {
  if (isWin(ctx)) return true;
  const uid = ctx.uid;
  if (uid === 0) return true;
  const info = safeLstat(targetPath);
  const parent = safeStat(dirname(targetPath));
  if (parent) {
    if (uid !== undefined && parent.uid === 0 && uid !== 0) return false;
    if (uid !== undefined && parent.uid === uid && (parent.mode & 0o200) === 0) return false;
  }
  if (info && !info.isSymbolicLink()) {
    if (uid !== undefined && info.uid === 0 && uid !== 0) return false;
  }
  return true;
}

function nextBackupPath(path: string): string {
  const first = `${path}${BACKUP_SUFFIX}`;
  if (!safeLstat(first)) return first;
  for (let i = 2; i < 1000; i++) {
    const candidate = `${first}.${i}`;
    if (!safeLstat(candidate)) return candidate;
  }
  return `${first}.${process.pid}`;
}

function readTagFile(path: string): string | undefined {
  const text = read(path);
  return text === undefined ? undefined : text.trim() || undefined;
}

function optDir(ctx: MigrateContext): string {
  return join(ctx.prefix, "opt", "hexu");
}

function binDir(ctx: MigrateContext): string {
  return join(ctx.prefix, "bin");
}

function currentReleaseName(ctx: MigrateContext): string | undefined {
  const opt = optDir(ctx);
  const cur = join(opt, "current");
  const name = isWin(ctx) ? readTagFile(cur) : safeReadlink(cur);
  return name && name !== "." && name !== ".." && basename(name) === name ? name : undefined;
}

function releaseBinaryIn(directory: string, ctx: MigrateContext): string | undefined {
  const exe = exeSuffix(ctx);
  for (const name of [`hexud${exe}`, `paseo${exe}`]) {
    const file = join(directory, name);
    if (existsSync(file)) return file;
  }
  return undefined;
}

function installedPaseoIn(ctx: MigrateContext): string | undefined {
  const opt = optDir(ctx);
  const dir = join(opt, isWin(ctx) ? (currentReleaseName(ctx) ?? "") : "current");
  return releaseBinaryIn(dir, ctx);
}

/** Returns undefined if missing, "" if foreign (not owned by hexu), or the hexu-owned target path. */
function launcherTargetIn(link: string, ctx: MigrateContext): string | undefined {
  const info = safeLstat(link);
  if (!info) return undefined;
  const opt = optDir(ctx);
  const exe = exeSuffix(ctx);
  const allowed = [`hexud${exe}`, `paseo${exe}`];
  if (!isWin(ctx)) {
    if (!info.isSymbolicLink()) return "";
    const target = readlinkSync(link);
    return allowed.some((name) => target === join(opt, "current", name)) ? target : "";
  }
  if (!info.isFile()) return "";
  const text = read(link) ?? "";
  const match = /^@echo off\r\nREM hexu\r\n"([^"]+)" %\*\r\n$/.exec(text);
  if (!match) return "";
  const target = match[1];
  if (dirname(dirname(target)) !== opt) return "";
  return allowed.includes(basename(target)) ? target : "";
}

function isHexuManagedLink(link: string, ctx: MigrateContext): boolean {
  const target = launcherTargetIn(link, ctx);
  return target !== undefined && target !== "";
}

function pointsIntoOpt(path: string, ctx: MigrateContext): boolean {
  const opt = optDir(ctx);
  const raw = safeReadlink(path);
  if (raw) {
    const resolved = raw.startsWith("/") || /^[A-Za-z]:[\\/]/.test(raw) ? raw : resolve(dirname(path), raw);
    if (isUnder(opt, resolved)) return true;
  }
  const real = safeRealpath(path);
  return real ? isUnder(opt, real) : false;
}

function standaloneUnpackRoot(ctx: MigrateContext): string {
  const override = ctx.env.HEXUD_DIR?.trim();
  if (override) return resolve(override);
  if (isWin(ctx)) {
    const base = ctx.env.LOCALAPPDATA?.trim() || join(ctx.homeDir, "AppData", "Local");
    return join(base, "hexud");
  }
  return join(ctx.xdgDataHome, "hexud");
}

function readSmallText(path: string, limit = 8192): string {
  try {
    const info = statSync(path);
    if (!info.isFile() || info.size === 0) return "";
    if (info.size <= limit) return readFileSync(path, "utf8");
    return readFileSync(path).subarray(0, limit).toString("utf8");
  } catch {
    return "";
  }
}

function classifyBinary(entryPath: string, ctx: MigrateContext): { kind: string; target: string | null; manualRemove: string | null } {
  const info = safeLstat(entryPath);
  if (!info) return { kind: "missing", target: null, manualRemove: null };
  const linkTarget = info.isSymbolicLink() ? readlinkSync(entryPath) : null;
  const resolvedLink = linkTarget
    ? (linkTarget.startsWith("/") || /^[A-Za-z]:[\\/]/.test(linkTarget) ? linkTarget : resolve(dirname(entryPath), linkTarget))
    : null;
  const exists = existsSync(entryPath);
  const real = exists ? safeRealpath(entryPath) ?? entryPath : resolvedLink ?? entryPath;
  const opt = optDir(ctx);
  const bin = binDir(ctx);

  if (info.isSymbolicLink() && !exists) {
    if (resolvedLink && isUnder(opt, resolvedLink)) {
      return { kind: "hexu-broken-symlink", target: linkTarget, manualRemove: null };
    }
    return { kind: "broken-symlink", target: linkTarget, manualRemove: `rm "${entryPath}"` };
  }

  if (isHexuManagedLink(entryPath, ctx)) {
    return { kind: "hexu-managed", target: linkTarget ?? launcherTargetIn(entryPath, ctx) ?? null, manualRemove: null };
  }
  if (samePath(dirname(entryPath), bin, isWin(ctx)) && basename(entryPath) === `hexu${exeSuffix(ctx)}`) {
    return { kind: "hexu-managed", target: linkTarget, manualRemove: null };
  }
  if (samePath(dirname(entryPath), bin, isWin(ctx)) && basename(entryPath) === "hexu-ui" && linkTarget && linkTarget.startsWith(opt + "/")) {
    return { kind: "hexu-managed", target: linkTarget, manualRemove: null };
  }
  if (pointsIntoOpt(entryPath, ctx)) {
    return { kind: "hexu-stale", target: linkTarget, manualRemove: null };
  }

  const unpackRoot = standaloneUnpackRoot(ctx);
  if (isUnder(unpackRoot, real)) {
    return { kind: "standalone-unpack", target: real, manualRemove: `rm -rf "${unpackRoot}"` };
  }

  const combined = `${entryPath} ${linkTarget ?? ""} ${real}`.toLowerCase();
  const sample = info.isFile() || (info.isSymbolicLink() && exists) ? readSmallText(entryPath, 4096) : "";
  const sampleLower = sample.toLowerCase();

  if (combined.includes("/nix/store") || combined.includes(".nix-profile") || combined.includes("/nix/var/nix")) {
    return { kind: "nix", target: linkTarget ?? real, manualRemove: "nix profile remove paseo" };
  }
  if (combined.includes("/opt/homebrew/") || combined.includes("/cellar/") || combined.includes("/linuxbrew/")) {
    const pkg = basename(entryPath).includes("bun") ? "paseo-bun" : basename(entryPath) === "hexu" ? "hexu" : "paseo";
    return { kind: "homebrew", target: linkTarget ?? real, manualRemove: `brew uninstall ${pkg}` };
  }
  if (combined.includes(".bun/") || combined.includes(".bun\\") || sampleLower.includes(".bun")) {
    const pkg = sampleLower.includes("@getpaseo/cli") || combined.includes("@getpaseo") ? "@getpaseo/cli" : basename(entryPath);
    return { kind: "bun-global", target: linkTarget ?? real, manualRemove: `bun remove -g ${pkg}` };
  }
  if (combined.includes("/pnpm/") || combined.includes("\\pnpm\\") || sampleLower.includes("pnpm")) {
    return { kind: "pnpm-global", target: linkTarget ?? real, manualRemove: "pnpm remove -g @getpaseo/cli" };
  }
  if (combined.includes("/yarn/") || combined.includes(".yarn/") || sampleLower.includes("yarn")) {
    return { kind: "yarn-global", target: linkTarget ?? real, manualRemove: "yarn global remove @getpaseo/cli" };
  }
  if (combined.includes("/scoop/") || combined.includes("\\scoop\\")) {
    return { kind: "scoop", target: linkTarget ?? real, manualRemove: "scoop uninstall paseo" };
  }
  if (combined.includes("\\chocolatey\\")) {
    return { kind: "chocolatey", target: linkTarget ?? real, manualRemove: "choco uninstall paseo" };
  }
  if (combined.includes("\\winget\\")) {
    return { kind: "winget", target: linkTarget ?? real, manualRemove: "winget uninstall paseo" };
  }
  if (
    combined.includes("/.nvm/") ||
    combined.includes("/.fnm/") ||
    combined.includes("/.volta/") ||
    combined.includes("/.asdf/") ||
    combined.includes("/.local/share/mise/") ||
    combined.includes("/.nodenv/") ||
    combined.includes("/.proto/")
  ) {
    return { kind: "version-manager", target: linkTarget ?? real, manualRemove: "npm uninstall -g @getpaseo/cli" };
  }
  if (
    combined.includes("node_modules/@getpaseo") ||
    combined.includes("node_modules\\@getpaseo") ||
    combined.includes(".npm-global") ||
    combined.includes("\\npm\\") ||
    sampleLower.includes("@getpaseo/cli") ||
    sampleLower.includes("node_modules")
  ) {
    const needsSudo = !isWin(ctx) && (entryPath.startsWith("/usr/") || real.startsWith("/usr/"));
    return {
      kind: "npm-global",
      target: linkTarget ?? real,
      manualRemove: `${needsSudo ? "sudo " : ""}npm uninstall -g @getpaseo/cli`,
    };
  }
  if (combined.includes("/usr/lib/hexu") || (entryPath.startsWith("/usr/bin/") && basename(entryPath).startsWith("paseo"))) {
    return { kind: "system-package", target: linkTarget ?? real, manualRemove: null };
  }
  if (!isWin(ctx) && (entryPath.startsWith("/usr/bin/") || entryPath.startsWith("/usr/local/bin/") || entryPath.startsWith("/bin/"))) {
    return { kind: "system-path", target: linkTarget ?? real, manualRemove: `sudo rm "${entryPath}"` };
  }
  if (sample.startsWith("#!") && (sampleLower.includes("node") || sampleLower.includes("bun"))) {
    return { kind: "js-shim", target: linkTarget ?? real, manualRemove: `rm "${entryPath}"` };
  }
  return { kind: "foreign", target: linkTarget ?? real, manualRemove: `rm "${entryPath}"` };
}

function splitPathEnv(ctx: MigrateContext): string[] {
  const raw = ctx.env.PATH ?? ctx.env.Path ?? "";
  if (!raw) return [];
  const delim = pathDelimiter(ctx);
  return raw
    .split(delim)
    .map((dir) => dir.trim().replace(/^"|"$/g, ""))
    .filter((dir) => dir.length > 0);
}

function findOnPath(name: string, ctx: MigrateContext): string | null {
  const dirs = splitPathEnv(ctx);
  const candidates = isWin(ctx) ? [`${name}.exe`, `${name}.cmd`, `${name}.bat`, name] : [name];
  for (const dir of dirs) {
    for (const file of candidates) {
      const full = join(dir, file);
      if (existsSync(full)) return full;
    }
  }
  return null;
}

function parsePidLock(home: string): PidLockRecord | null {
  const raw = read(join(home, "paseo.pid"));
  if (!raw) return null;
  try {
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    if (typeof parsed.pid !== "number" || !Number.isInteger(parsed.pid) || parsed.pid <= 0) return null;
    if (typeof parsed.startedAt !== "string") return null;
    return {
      pid: parsed.pid,
      startedAt: parsed.startedAt,
      listen: typeof parsed.listen === "string" ? parsed.listen : null,
      desktopManaged: parsed.desktopManaged === true,
      bootId: typeof parsed.bootId === "string" ? parsed.bootId : undefined,
    };
  } catch {
    return null;
  }
}

function isLockAlive(lock: PidLockRecord, ctx: MigrateContext): boolean {
  const thisBoot = ctx.currentBootIdFn();
  if (lock.bootId && thisBoot) {
    if (lock.bootId !== thisBoot) return false;
  } else {
    const stamped = Date.parse(lock.startedAt);
    if (!Number.isNaN(stamped)) {
      const bootApprox = Date.now() - ctx.uptimeSecFn() * 1000 - 5_000;
      if (stamped < bootApprox) return false;
    }
  }
  return ctx.isPidRunningFn(lock.pid);
}

function isAncestorOfSelf(targetPid: number, ctx: MigrateContext): boolean {
  if (ctx.platform !== "linux") return false;
  for (let current = process.pid; current > 1; ) {
    if (current === targetPid) return true;
    const status = read(join(ctx.systemPaths.procRoot, String(current), "status"));
    const ppid = Number(/^PPid:\s+(\d+)/m.exec(status ?? "")?.[1] ?? 0);
    if (!(ppid > 1) || ppid === current) break;
    current = ppid;
  }
  return false;
}

function daemonServiceFromCgroup(pid: number, ctx: MigrateContext): string | null {
  if (ctx.platform !== "linux") return null;
  const text = read(join(ctx.systemPaths.procRoot, String(pid), "cgroup"));
  if (!text) return null;
  const match = /\/([^/\s]+\.service)(?:\/|$)/m.exec(text);
  return match ? match[1] : null;
}

function classifyDaemonRuntime(exe: string | null, cmdline: string | null, ctx: MigrateContext): string {
  const text = `${exe ?? ""} ${cmdline ?? ""}`.toLowerCase();
  if (exe && isUnder(optDir(ctx), exe)) return "hexu";
  if (exe && isUnder(standaloneUnpackRoot(ctx), exe)) return "standalone hexud";
  if (text.includes("/usr/lib/hexu")) return "system-packaged hexu";
  if (text.includes("paseo-bun") || text.includes("/.bun/") || basename(exe ?? "") === "bun") return "Paseo Bun";
  if (basename(exe ?? "") === "node" || text.includes("node_modules")) return "Node.js Paseo";
  return exe ? `another installation (${exe})` : "another installation";
}

function targetSystemdExec(ctx: MigrateContext): string {
  const defaultPrefix = join(ctx.homeDir, ".local");
  if (samePath(ctx.prefix, defaultPrefix, isWin(ctx))) return "%h/.local/bin/hexud";
  return join(binDir(ctx), "hexud");
}

function isTargetSystemdExec(execValue: string, ctx: MigrateContext): boolean {
  const normalized = execValue.replace(/%%|%h|\$\$/g, (token) => token === "%h" ? ctx.homeDir : token[0]);
  const expectedLink = join(binDir(ctx), "hexud");
  const expectedOpt = join(optDir(ctx), "current", "hexud");
  return normalized.includes(expectedLink) || normalized.includes(expectedOpt);
}

function systemdEscape(value: string): string {
  const literal = value.startsWith("%h/") ? value : value.replace(/%/g, "%%").replace(/\$/g, "$$$$");
  return literal.replace(/\\/g, "\\\\").replace(/"/g, '\\"').replace(/\n/g, "\\n").replace(/\r/g, "\\r");
}

function systemdQuoteIfNeeded(value: string): string {
  const escaped = systemdEscape(value);
  return /[\s"'\\]/.test(value) ? `"${escaped}"` : escaped;
}

/** Rewrites an ExecStart value pointing at regular Paseo/Node/Bun to point at hexud. Returns null if unsafe/unknown. */
export function rewriteSystemdExecStart(value: string, targetExec: string): string | null {
  const trimmed = value.trim();
  if (!trimmed) return null;

  // Preserve leading systemd modifier prefixes (-, @, +, !, !!)
  const prefixMatch = /^([-@+!]+)(.*)$/.exec(trimmed);
  const modifier = prefixMatch ? prefixMatch[1] : "";
  const body = prefixMatch ? prefixMatch[2] : trimmed;

  // Pattern 1: hexu-ui-style quoted shell argv: "/bin/zsh" "-ilc" "exec \"$$0\" \"$$@\"" "<old>" "daemon" ...
  const hexuUiShell = /^("(?:[^"\\]|\\.)*"\s+"-[a-z]*c"\s+"(?:[^"\\]|\\.)*exec(?:[^"\\]|\\.)*"\s+)"((?:[^"\\]|\\.)*)"(\s+"daemon"[\s\S]*)$/.exec(body);
  if (hexuUiShell) {
    const escaped = systemdEscape(targetExec);
    return `${modifier}${hexuUiShell[1]}"${escaped}"${hexuUiShell[3]}`;
  }

  // Pattern 2: shell -ilc "exec <old> daemon ..." or -lc 'exec <old> daemon ...'
  const shellCmd = /^(\S+\s+-[a-z]*c\s+)(["'])(\s*exec\s+)([\s\S]*?)\2$/.exec(body);
  if (shellCmd) {
    // A path embedded in shell source needs different quoting from an argv element.
    if (!/^(?:%h)?[a-zA-Z0-9_.+/-]+$/.test(targetExec)) return null;
    const inner = shellCmd[4].trim();
    const rewrittenInner = rewriteDirectCommand(inner, targetExec);
    if (!rewrittenInner) return null;
    return `${modifier}${shellCmd[1]}${shellCmd[2]}${shellCmd[3]}${rewrittenInner}${shellCmd[2]}`;
  }

  // Pattern 3: direct invocation: <old> daemon ... OR <node|bun> <.../paseo> daemon ...
  const direct = rewriteDirectCommand(body, targetExec);
  if (!direct) return null;
  return `${modifier}${direct}`;
}

function splitFirstToken(input: string): { token: string; unquoted: string; rest: string } | null {
  const s = input.trimStart();
  if (!s) return null;
  if (s[0] === '"' || s[0] === "'") {
    const quote = s[0];
    let i = 1;
    let out = "";
    while (i < s.length) {
      if (quote === '"' && s[i] === "\\" && i + 1 < s.length) {
        out += s[i + 1];
        i += 2;
        continue;
      }
      if (s[i] === quote) {
        return { token: s.slice(0, i + 1), unquoted: out, rest: s.slice(i + 1) };
      }
      out += s[i];
      i++;
    }
    return null;
  }
  const space = s.search(/\s/);
  if (space < 0) return { token: s, unquoted: s, rest: "" };
  return { token: s.slice(0, space), unquoted: s.slice(0, space), rest: s.slice(space) };
}

function looksLikePaseoCommand(token: string): boolean {
  const base = basename(token).toLowerCase();
  return (
    base === "paseo" ||
    base === "paseo-bun" ||
    base === "hexud" ||
    base === "paseo.js" ||
    base === "paseo.mjs" ||
    token.toLowerCase().includes("@getpaseo/cli") ||
    token.toLowerCase().includes("hexud")
  );
}

function looksLikeJsRuntime(token: string): boolean {
  const base = basename(token).toLowerCase();
  return base === "node" || base === "nodejs" || base === "bun" || base === "tsx";
}

function rewriteDirectCommand(body: string, targetExec: string): string | null {
  const first = splitFirstToken(body);
  if (!first) return null;
  const quotedTarget = systemdQuoteIfNeeded(targetExec);

  if (looksLikePaseoCommand(first.unquoted)) {
    return `${quotedTarget}${first.rest}`;
  }
  if (looksLikeJsRuntime(first.unquoted)) {
    const second = splitFirstToken(first.rest);
    if (second && looksLikePaseoCommand(second.unquoted)) {
      return `${quotedTarget}${second.rest}`;
    }
  }
  return null;
}

function updateSystemdFileContent(content: string, targetExec: string): string | null {
  const lines = content.split("\n");
  let lastExecIndex = -1;
  for (let i = 0; i < lines.length; i++) {
    const match = /^\s*ExecStart\s*=(.*)$/.exec(lines[i]);
    if (match && match[1].trim().length > 0) lastExecIndex = i;
  }
  if (lastExecIndex < 0) return null;
  const rawValue = /^\s*ExecStart\s*=(.*)$/.exec(lines[lastExecIndex])![1];
  const rewritten = rewriteSystemdExecStart(rawValue, targetExec);
  if (!rewritten) return null;
  lines[lastExecIndex] = `ExecStart=${rewritten}`;
  for (let i = 0; i < lines.length; i++) {
    const reload = /^\s*ExecReload\s*=(.+)$/.exec(lines[i]);
    if (!reload || !/\bdaemon\s+restart\b/.test(reload[1])) continue;
    const command = rewriteSystemdExecStart(reload[1], targetExec);
    if (command) lines[i] = `ExecReload=${command}`;
  }
  return lines.join("\n");
}

function parseEffectiveSystemdExec(files: string[]): { file: string; value: string } | null {
  let effective: { file: string; value: string } | null = null;
  for (const file of files) {
    const text = read(file);
    if (text === undefined) continue;
    for (const line of text.split("\n")) {
      const trimmed = line.trim();
      if (!trimmed || trimmed.startsWith("#") || trimmed.startsWith(";")) continue;
      const match = /^ExecStart\s*=(.*)$/.exec(trimmed);
      if (!match) continue;
      const val = match[1].trim();
      if (val === "") effective = null;
      else effective = { file, value: val };
    }
  }
  return effective;
}

function parseEffectiveSystemdKillMode(files: string[]): string | null {
  let effective: string | null = null;
  for (const file of files) {
    const text = read(file);
    if (text === undefined) continue;
    let inService = false;
    for (const line of text.split("\n")) {
      const trimmed = line.trim();
      if (!trimmed || trimmed.startsWith("#") || trimmed.startsWith(";")) continue;
      if (trimmed.startsWith("[") && trimmed.endsWith("]")) {
        inService = trimmed.toLowerCase() === "[service]";
        continue;
      }
      if (!inService) continue;
      const match = /^KillMode\s*=(.*)$/.exec(trimmed);
      if (!match) continue;
      const val = match[1].trim().toLowerCase();
      if (val) effective = val;
    }
  }
  return effective;
}

function upsertSystemdKillModeProcess(content: string): string {
  const lines = content.split("\n");
  let inService = false;
  let serviceEnd = -1;
  let killModeIdx = -1;
  for (let i = 0; i < lines.length; i++) {
    const trimmed = lines[i].trim();
    if (trimmed.startsWith("[") && trimmed.endsWith("]")) {
      if (inService) {
        serviceEnd = i;
        break;
      }
      inService = trimmed.toLowerCase() === "[service]";
      continue;
    }
    if (inService && /^\s*KillMode\s*=/.test(lines[i])) {
      killModeIdx = i;
    }
  }
  if (killModeIdx >= 0) {
    lines[killModeIdx] = "KillMode=process";
    return lines.join("\n");
  }
  if (inService) {
    const insertAt = serviceEnd >= 0 ? serviceEnd : lines.length;
    lines.splice(insertAt, 0, "KillMode=process");
    return lines.join("\n");
  }
  const trimmedEnd = content.replace(/\n*$/, "");
  return `${trimmedEnd}\n\n[Service]\nKillMode=process\n`;
}

function renderSystemdDropIn(rewrittenExec: string, execReload?: string): string {
  return [
    "# Written by hexu migrate. Remove this file to revert to the vendor unit.",
    "[Service]",
    "KillMode=process",
    "ExecStart=",
    `ExecStart=${rewrittenExec}`,
    ...(execReload ? ["ExecReload=", `ExecReload=${execReload}`] : []),
    "",
  ].join("\n");
}

function renderSystemdKillModeDropIn(): string {
  return [
    "# Written by hexu migrate so detached agent processes and terminals survive service restarts.",
    "[Service]",
    "KillMode=process",
    "",
  ].join("\n");
}

function renderNewSystemdUserUnit(ctx: MigrateContext, managerEnv: string): string {
  const managerPath = /^PATH=(.*)$/m.exec(managerEnv)?.[1] ?? "";
  const dirs = [binDir(ctx), ...managerPath.split(":"), "/usr/local/bin", "/usr/bin", "/bin"];
  const path = [...new Set(dirs.filter((dir) => dir.startsWith("/") && !/[:\r\n"'\\]/.test(dir)))].join(":");
  const execBin = systemdQuoteIfNeeded(targetSystemdExec(ctx));
  const defaultHome = join(ctx.homeDir, ".paseo");
  const homeArg = samePath(ctx.paseoHome, defaultHome, false)
    ? "%h/.paseo"
    : systemdQuoteIfNeeded(ctx.paseoHome);
  return [
    "# Created by hexu",
    "[Unit]",
    "Description=hexu daemon",
    // Both daemons use one home and one port, so starting either unit ends the other first.
    `Conflicts=${PASEO_UNIT}`,
    `After=${PASEO_UNIT} network-online.target`,
    "Wants=network-online.target",
    "",
    "[Service]",
    "Type=simple",
    "KillMode=process",
    `Environment="PATH=${path.replace(/%/g, "%%")}"`,
    `ExecStart=${execBin} daemon run --home ${homeArg}`,
    `ExecReload=${execBin} daemon restart --home ${homeArg}`,
    "Restart=on-failure",
    "RestartSec=3",
    "",
    "[Install]",
    "WantedBy=default.target",
    "",
  ].join("\n");
}

/** `hexu.service` and its drop-ins, with the settings of `unit`, which they replace. */
function takeOverFiles(unit: string, files: string[], dest: string, targetExec: string): Array<{ path: string; body: string }> {
  const keepsProcesses = parseEffectiveSystemdKillMode(files) === "process";
  const order = `[Unit]\nConflicts=${unit}\nAfter=${unit}\n`;
  return files.map((file, index) => {
    const text = read(file) ?? "";
    let body = updateSystemdFileContent(text, targetExec) ?? text;
    if (!keepsProcesses && (index === 0 || /^\s*KillMode\s*=/m.test(body))) body = upsertSystemdKillModeProcess(body);
    if (index > 0) return { path: join(`${dest}.d`, basename(file)), body };
    body = body.includes("[Unit]\n") ? body.replace("[Unit]\n", () => order) : `${order}\n${body}`;
    return { path: dest, body: `# Created by hexu from ${unit}\n${body}` };
  });
}

/** Creates `files` and lets `hexu.service` start on login if `unit` did. Undoes all of it on failure. */
function takeOverUnit(ctx: MigrateContext, unit: string, enabled: boolean, files: Array<{ path: string; body: string }>): void {
  const live = existsSync(ctx.systemPaths.systemdRuntime);
  const systemctl = (...args: string[]) => {
    const res = ctx.runCommand("systemctl", ["--user", ...args]);
    if (res.status !== 0) fail("io", `systemctl --user ${args.join(" ")} failed: ${res.stderr.trim()}`);
  };
  if (safeLstat(files[0].path)) fail("conflict", `refusing to overwrite existing unit ${files[0].path}`);
  try {
    for (const { path, body } of files) {
      mkdirSync(dirname(path), { recursive: true });
      replaceFile(path, body, 0o600);
    }
    if (live) systemctl("daemon-reload");
    if (enabled) {
      systemctl("disable", unit);
      systemctl("enable", HEXU_UNIT);
    }
  } catch (error) {
    if (enabled) ctx.runCommand("systemctl", ["--user", "disable", HEXU_UNIT]);
    for (const { path } of files) rmSync(path, { force: true });
    if (live) ctx.runCommand("systemctl", ["--user", "daemon-reload"]);
    if (enabled) ctx.runCommand("systemctl", ["--user", "enable", unit]);
    throw error;
  }
}

function parseAssertMountPoints(files: string[], homeDir: string): string[] {
  const mounts: string[] = [];
  for (const file of files) {
    const text = read(file);
    if (text === undefined) continue;
    for (const line of text.split("\n")) {
      const trimmed = line.trim();
      if (!trimmed || trimmed.startsWith("#") || trimmed.startsWith(";")) continue;
      const match = /^AssertPathIsMountPoint\s*=(.*)$/.exec(trimmed);
      if (!match) continue;
      let val = match[1].trim();
      if (val === "") {
        mounts.length = 0;
        continue;
      }
      if (val.startsWith("!")) continue;
      if (val.startsWith("|")) val = val.slice(1).trim();
      const expanded = val.replace(/%h/g, homeDir);
      if (expanded && !mounts.includes(expanded)) mounts.push(expanded);
    }
  }
  return mounts;
}

function isPathMounted(targetPath: string, mountsFile: string): boolean {
  const norm = safeRealpath(targetPath) ?? resolve(targetPath);
  if (norm === "/") return true;
  if (existsSync(mountsFile)) {
    const text = read(mountsFile);
    if (text) {
      for (const line of text.split("\n")) {
        if (!line.trim()) continue;
        const fields = line.split(" ");
        // /proc/self/mountinfo has mount point in field 4 (0-indexed)
        if (fields.length >= 5) {
          const mp = fields[4].replace(/\\040/g, " ");
          if (mp === norm || mp === resolve(targetPath)) return true;
        }
      }
      return false;
    }
  }
  const info = safeStat(norm);
  const parent = safeStat(dirname(norm));
  if (!info || !parent) return false;
  return info.dev !== parent.dev;
}

function isDesktopEntryHidden(content: string): boolean {
  return /^\s*Hidden\s*=\s*true\s*$/im.test(content);
}

function disableDesktopEntryContent(content: string): string {
  if (/^\s*Hidden\s*=.*$/im.test(content)) {
    return content.replace(/^\s*Hidden\s*=.*$/im, "Hidden=true");
  }
  const sepNl = content.endsWith("\n") ? "" : "\n";
  return `${content}${sepNl}Hidden=true\n`;
}

function desktopExecMatches(content: string, expectedBin: string): boolean {
  const match = /^\s*Exec\s*=(.*)$/m.exec(content);
  if (!match) return false;
  const first = splitFirstToken(match[1].trim());
  if (!first) return false;
  return samePath(first.unquoted, expectedBin, false);
}

function findOldPaseoReferencesInText(text: string): string[] {
  const hits: string[] = [];
  const patterns = [
    /[^\s"'`]*paseo-bun[^\s"'`]*/gi,
    /[^\s"'`]*node_modules[\\/]@getpaseo[\\/]cli[^\s"'`]*/gi,
    /(?:\/usr\/bin|\/usr\/local\/bin|\/opt\/homebrew\/bin|\/\.bun\/bin|\/\.nvm\/[^"'\s]+\/bin|\/\.volta\/bin|\/\.asdf\/shims|\/\.local\/share\/mise\/shims)\/paseo(?:\b|$)/g,
  ];
  for (const re of patterns) {
    let m: RegExpExecArray | null;
    while ((m = re.exec(text)) !== null) {
      const val = m[0];
      if (val.toLowerCase().includes("hexud")) continue;
      if (!hits.includes(val)) hits.push(val);
    }
  }
  return hits;
}

function parseGlibcVersion(output: string): { major: number; minor: number } | null {
  const firstLine = output.split("\n")[0] ?? "";
  if (!/gnu libc|glibc/i.test(firstLine)) return null;
  const match = /(\d+)\.(\d+)\s*$/.exec(firstLine.trim()) ?? /(\d+)\.(\d+)/.exec(firstLine);
  if (!match) return null;
  return { major: Number(match[1]), minor: Number(match[2]) };
}

function installGitHint(ctx: MigrateContext): string {
  if (ctx.platform === "darwin") return "xcode-select --install";
  if (isWin(ctx)) return "winget install Git.Git";
  if (existsSync(ctx.systemPaths.pacmanDb)) return "sudo pacman -S git";
  if (existsSync(ctx.systemPaths.dpkgStatus)) return "sudo apt install git";
  if (ctx.systemPaths.rpmDbs.some((db) => existsSync(db))) return "sudo dnf install git";
  return "install git using your system package manager";
}

function collectOrphanedPaseoProcesses(
  ctx: MigrateContext,
  livePid: number | null,
  liveWorker: number | null,
): Array<{ pid: number; cmdline: string }> {
  if (ctx.platform !== "linux") return [];
  const procRoot = ctx.systemPaths.procRoot;
  if (!existsSync(procRoot)) return [];

  const isDescendantOf = (pid: number, ancestor: number): boolean => {
    let current = pid;
    for (let depth = 0; depth < 16 && current > 1; depth++) {
      if (current === ancestor) return true;
      const status = read(join(procRoot, String(current), "status"));
      const ppid = Number(/^PPid:\s+(\d+)/m.exec(status ?? "")?.[1] ?? 0);
      if (!(ppid > 1) || ppid === current) break;
      current = ppid;
    }
    return false;
  };

  const orphans: Array<{ pid: number; cmdline: string }> = [];
  for (const entry of safeReaddir(procRoot)) {
    if (!/^\d+$/.test(entry)) continue;
    const pid = Number(entry);
    if (pid === process.pid || pid === livePid || pid === liveWorker) continue;
    if (livePid !== null && isDescendantOf(pid, livePid)) continue;
    const exe = ctx.processExecutableFn(pid);
    const cmdline = ctx.processCmdlineFn(pid);
    const exeBase = exe ? basename(exe).replace(/ \(deleted\)$/, "") : "";
    const firstArg = cmdline ? basename(cmdline.split(/\s+/)[0] ?? "") : "";
    const isPaseoWorker =
      PASEO_WORKER_NAMES.includes(exeBase) ||
      PASEO_WORKER_NAMES.includes(firstArg) ||
      (cmdline !== null && /\bpaseo-(?:daemon|worker|terminal-worker|speech-worker)\b/.test(cmdline));
    if (isPaseoWorker) {
      orphans.push({ pid, cmdline: (cmdline ?? exe ?? exeBase).slice(0, 120) });
    }
  }
  return orphans.sort((a, b) => a.pid - b.pid);
}

function xmlEscape(value: string): string {
  return value.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

function parseLaunchdProgramStrings(content: string): string[] {
  const results: string[] = [];
  const progMatch = /<key>\s*Program\s*<\/key>\s*<string>([^<]+)<\/string>/.exec(content);
  if (progMatch) results.push(progMatch[1].trim());
  const argsMatch = /<key>\s*ProgramArguments\s*<\/key>\s*<array>([\s\S]*?)<\/array>/.exec(content);
  if (argsMatch) {
    const re = /<string>([^<]+)<\/string>/g;
    let m: RegExpExecArray | null;
    while ((m = re.exec(argsMatch[1])) !== null) results.push(m[1].trim());
  }
  return results;
}

export function rewriteLaunchdPlist(content: string, targetExec: string): string | null {
  const escaped = xmlEscape(targetExec);
  const program = /(<key>\s*Program\s*<\/key>\s*<string>)([^<]+)(<\/string>)/;
  const explicit = program.exec(content)?.[2].trim();
  const withProgram = (text: string) => text.replace(program, (_, start, _path, end) => start + escaped + end);
  const argsMatch = /(<key>\s*ProgramArguments\s*<\/key>\s*<array>)([\s\S]*?)(<\/array>)/.exec(content);
  if (argsMatch) {
    const body = argsMatch[2];
    const items: Array<{ full: string; value: string; index: number }> = [];
    const re = /<string>([^<]+)<\/string>/g;
    let m: RegExpExecArray | null;
    while ((m = re.exec(body)) !== null) {
      items.push({ full: m[0], value: m[1].trim(), index: m.index });
    }
    if (items.length > 0) {
      if (explicit && !looksLikePaseoCommand(explicit) && !looksLikeJsRuntime(explicit)) return null;
      if (looksLikePaseoCommand(items[0].value) && (!explicit || looksLikePaseoCommand(explicit))) {
        const updatedBody =
          body.slice(0, items[0].index) +
          `<string>${escaped}</string>` +
          body.slice(items[0].index + items[0].full.length);
        return withProgram(content.slice(0, argsMatch.index) + argsMatch[1] + updatedBody + argsMatch[3] + content.slice(argsMatch.index + argsMatch[0].length));
      }
      if (items.length >= 2 && looksLikeJsRuntime(items[0].value) && looksLikePaseoCommand(items[1].value)) {
        const updatedBody =
          body.slice(0, items[0].index) +
          `<string>${escaped}</string>` +
          body.slice(items[1].index + items[1].full.length);
        return withProgram(content.slice(0, argsMatch.index) + argsMatch[1] + updatedBody + argsMatch[3] + content.slice(argsMatch.index + argsMatch[0].length));
      }
    }
  }
  if (explicit && looksLikePaseoCommand(explicit)) return withProgram(content);
  return null;
}

function collectPluginServerEntries(home: string, configObj: Record<string, unknown> | null): Array<{ id: string; dir: string; required: boolean }> {
  if (configObj?.pluginsEnabled === false) return [];
  const found: Array<{ id: string; dir: string; required: boolean }> = [];
  const seen = new Set<string>();

  const checkDir = (id: string, dir: string, required: boolean) => {
    const resolved = resolve(dir);
    if (seen.has(resolved)) return;
    seen.add(resolved);
    if (!existsSync(resolved)) return;
    const hasServer = SERVER_PLUGIN_ENTRIES.some((entry) => existsSync(join(resolved, entry)));
    if (hasServer) found.push({ id, dir: resolved, required });
  };

  const configured = configObj?.plugins;
  if (configured && typeof configured === "object" && !Array.isArray(configured)) {
    for (const [id, entry] of Object.entries(configured as Record<string, unknown>)) {
      if (!entry || typeof entry !== "object") continue;
      const rec = entry as Record<string, unknown>;
      if (rec.enabled === false) continue;
      if (typeof rec.path === "string" && rec.path.length > 0) {
        checkDir(id, rec.path, rec.required === true);
      }
    }
  }

  // Also check managed plugins under <home>/plugins when not explicitly listed in config.json.
  const pluginsRoot = join(home, "plugins");
  if (existsSync(pluginsRoot)) {
    const scanPluginSubtree = (dir: string, depth: number, idHint: string) => {
      if (depth > 4) return;
      if (existsSync(join(dir, "paseo-plugin.json"))) {
        checkDir(idHint, dir, false);
        return;
      }
      for (const name of safeReaddir(dir)) {
        if (name === "node_modules" || name.startsWith(".")) continue;
        const child = join(dir, name);
        const info = safeLstat(child);
        if (info?.isDirectory()) scanPluginSubtree(child, depth + 1, depth === 0 ? name : idHint);
      }
    };
    scanPluginSubtree(pluginsRoot, 0, "plugin");
  }

  return found;
}

function findDotLocalHostnames(configObj: Record<string, unknown> | null, env: Record<string, string | undefined>): string[] {
  const hits: string[] = [];
  const addIfLocal = (value: unknown) => {
    if (typeof value !== "string") return;
    const matches = value.match(/[A-Za-z0-9-]+\.local\b/gi);
    if (!matches) return;
    for (const match of matches) {
      if (!hits.includes(match)) hits.push(match);
    }
  };
  addIfLocal(env.PASEO_LISTEN);
  if (!configObj) return hits;
  const daemon = configObj.daemon as Record<string, unknown> | undefined;
  if (daemon && typeof daemon === "object") {
    addIfLocal(daemon.listen);
    if (Array.isArray(daemon.hostnames)) {
      for (const h of daemon.hostnames) addIfLocal(h);
    }
    if (Array.isArray(daemon.allowedHosts)) {
      for (const h of daemon.allowedHosts) addIfLocal(h);
    }
  }
  const app = configObj.app as Record<string, unknown> | undefined;
  if (app && typeof app === "object") addIfLocal(app.baseUrl);
  return hits;
}

function collectUsedPathsFromProc(ctx: MigrateContext): { verified: boolean; executables: string[] } {
  if (ctx.platform !== "linux") return { verified: false, executables: [] };
  const procRoot = ctx.systemPaths.procRoot;
  if (!existsSync(procRoot)) return { verified: false, executables: [] };
  const executables: string[] = [];
  for (const entry of safeReaddir(procRoot)) {
    if (!/^\d+$/.test(entry)) continue;
    const pid = Number(entry);
    const exe = ctx.processExecutableFn(pid);
    if (exe) {
      executables.push(exe);
      continue;
    }
    const statPath = join(procRoot, entry, "stat");
    const info = safeStat(statPath);
    if (!info) continue;
    const text = read(statPath) ?? "";
    const state = /^\d+ \(.*\) (\S)/.exec(text)?.[1];
    if (state && !["Z", "X", "I"].includes(state) && ctx.uid !== undefined && info.uid === ctx.uid) {
      return { verified: false, executables };
    }
  }
  return { verified: true, executables };
}

function linkBinary(linkPath: string, targetBinary: string, ctx: MigrateContext): void {
  mkdirSync(dirname(linkPath), { recursive: true });
  if (isWin(ctx)) {
    replaceFile(linkPath, `@echo off\r\n${WIN_SHIM_MARKER}\r\n"${targetBinary}" %*\r\n`);
  } else {
    replaceLink(targetBinary, linkPath);
  }
}

function backupPathEntry(srcPath: string, backupPath: string): void {
  const stat = safeLstat(srcPath);
  if (!stat) return;
  if (stat.isSymbolicLink()) {
    symlinkSync(readlinkSync(srcPath), backupPath);
  } else {
    copyFileSync(srcPath, backupPath);
  }
}

function backupAndReplaceLink(linkPath: string, targetBinary: string, ctx: MigrateContext): string {
  const backupPath = nextBackupPath(linkPath);
  // Create backup first and swap via replaceLink/replaceFile so the launcher is never absent.
  backupPathEntry(linkPath, backupPath);
  try {
    linkBinary(linkPath, targetBinary, ctx);
  } catch (error) {
    rmSync(backupPath, { force: true });
    throw error;
  }
  return backupPath;
}

function releaseDesktopFile(dir: string): string | undefined {
  const file = join(dir, "hexu.desktop");
  return existsSync(file) ? file : undefined;
}

function linkUiFiles(ctx: MigrateContext, backupUnmanagedDesktop = false): string | null {
  const opt = optDir(ctx);
  const bin = binDir(ctx);
  const appImageTarget = join(opt, "current", "hexu-ui.AppImage");
  const uiTarget = existsSync(appImageTarget) ? appImageTarget : join(opt, "current", "hexu-ui");
  const uiLink = join(bin, "hexu-ui");
  const uiEntry = join(ctx.prefix, "share", "applications", "hexu.desktop");
  if (!existsSync(uiTarget)) return null;
  mkdirSync(bin, { recursive: true });
  replaceLink(uiTarget, uiLink);
  let backupPath: string | null = null;
  const desktopSrc = releaseDesktopFile(join(opt, "current"));
  if (desktopSrc !== undefined) {
    const entry = readFileSync(desktopSrc, "utf8")
      .replace(/^Exec=.*$/m, () => `Exec="${uiLink.replace(/["\\`$]/g, "\\$&").replace(/%/g, "%%")}"`)
      .replace(/^Icon=.*$/m, () => `Icon=${join(opt, "current", "hexu.png")}`)
      .replace(/\n*$/, `\n${UI_MARKER}\n`);
    const existing = read(uiEntry);
    if (existing === undefined || existing.includes(UI_MARKER)) {
      mkdirSync(dirname(uiEntry), { recursive: true });
      replaceFile(uiEntry, entry);
    } else if (backupUnmanagedDesktop) {
      backupPath = nextBackupPath(uiEntry);
      replaceFile(backupPath, existing);
      replaceFile(uiEntry, entry);
    }
  }
  return backupPath;
}

function installClangHint(ctx: MigrateContext): string {
  if (ctx.platform === "darwin") return "xcode-select --install";
  if (isWin(ctx)) return "winget install LLVM.LLVM";
  if (existsSync(ctx.systemPaths.pacmanDb)) return "sudo pacman -S clang";
  if (existsSync(ctx.systemPaths.dpkgStatus)) return "sudo apt install clang";
  if (ctx.systemPaths.rpmDbs.some((db) => existsSync(db))) return "sudo dnf install clang";
  return "install clang using your system package manager";
}

function inspectAndPlan(ctx: MigrateContext, options: MigrateOptions): {
  pathEntries: PathBinary[];
  findings: MigrationFinding[];
  actions: InternalAction[];
  manualSteps: string[];
} {
  const findings: MigrationFinding[] = [];
  const actions: InternalAction[] = [];
  const manualSteps: string[] = [];
  const seenFindingKeys = new Set<string>();
  const opt = optDir(ctx);
  const bin = binDir(ctx);
  const win = isWin(ctx);
  const exe = exeSuffix(ctx);
  const paseoLink = join(bin, win ? "hexud.cmd" : "hexud");
  const aliasLink = join(bin, win ? "paseo.cmd" : "paseo");
  const uiLink = join(bin, "hexu-ui");
  const uiEntry = join(ctx.prefix, "share", "applications", "hexu.desktop");
  const installedBinary = installedPaseoIn(ctx);

  const addManual = (cmd: string | null) => {
    if (cmd && !manualSteps.includes(cmd)) manualSteps.push(cmd);
  };

  const addFinding = (finding: MigrationFinding, action?: InternalAction) => {
    const dedupeKey = `${finding.id}:${finding.path ?? ""}:${finding.source ?? ""}`;
    if (seenFindingKeys.has(dedupeKey)) return;
    seenFindingKeys.add(dedupeKey);
    findings.push(finding);
    if (action) actions.push(action);
    if (!finding.fixable && finding.manual_command) addManual(finding.manual_command);
  };

  // -------------------------------------------------------------------------
  // 1. Scan PATH in exact precedence order
  // -------------------------------------------------------------------------
  const pathDirs = splitPathEnv(ctx);
  const namesToScan = win
    ? [
        { logical: "paseo", files: ["paseo.exe", "paseo.cmd", "paseo.bat", "paseo.ps1"] },
        { logical: "hexud", files: ["hexud.exe", "hexud.cmd", "hexud.bat", "hexud.ps1"] },
        { logical: "paseo-bun", files: ["paseo-bun.exe", "paseo-bun.cmd", "paseo-bun.bat", "paseo-bun.ps1"] },
        { logical: "hexu", files: ["hexu.exe", "hexu.cmd", "hexu.bat"] },
        { logical: "hexu-ui", files: ["hexu-ui.exe", "hexu-ui.cmd"] },
      ]
    : [
        { logical: "paseo", files: ["paseo"] },
        { logical: "hexud", files: ["hexud"] },
        { logical: "paseo-bun", files: ["paseo-bun"] },
        { logical: "hexu", files: ["hexu"] },
        { logical: "hexu-ui", files: ["hexu-ui"] },
      ];

  let hexuBinDirIndex = -1;
  const seenDirs = new Set<string>();
  const pathEntries: PathBinary[] = [];

  for (let dirIndex = 0; dirIndex < pathDirs.length; dirIndex++) {
    const dir = pathDirs[dirIndex];
    const dirKey = safeRealpath(dir) ?? resolve(dir);
    const normKey = win ? dirKey.toLowerCase() : dirKey;
    if (seenDirs.has(normKey)) continue;
    seenDirs.add(normKey);
    if (samePath(dir, bin, win) && hexuBinDirIndex < 0) hexuBinDirIndex = dirIndex;

    for (const item of namesToScan) {
      for (const file of item.files) {
        const full = join(dir, file);
        const info = safeLstat(full);
        if (!info || info.isDirectory()) continue;
        const classified = classifyBinary(full, ctx);
        const inHexuBin = samePath(dir, bin, win);
        const shadowsHexu =
          !inHexuBin &&
          classified.kind !== "hexu-managed" &&
          (hexuBinDirIndex < 0 || dirIndex < hexuBinDirIndex);
        pathEntries.push({
          name: item.logical,
          path: full,
          dir_index: dirIndex,
          kind: classified.kind,
          target: classified.target,
          shadows_hexu: shadowsHexu,
        });
      }
    }
  }

  if (hexuBinDirIndex < 0) {
    const shellName = basename(ctx.env.SHELL ?? "");
    const cmd = win
      ? `setx PATH "${bin};%PATH%"`
      : shellName === "fish"
        ? `fish_add_path "${bin}"`
        : `export PATH="${bin}:$PATH"`;
    addFinding({
      id: "path.missing_prefix_bin",
      category: "path",
      severity: "blocker",
      summary: `${bin} is not on PATH`,
      detail: `Commands installed by hexu (hexu, hexud, paseo, hexu-ui) will not be found in shells until ${bin} is added to PATH.`,
      path: bin,
      source: "path",
      fixable: false,
      action_id: null,
      manual_command: cmd,
    });
  }

  // Evaluate PATH shadowing and duplicate entries
  for (const entry of pathEntries) {
    const inHexuBin = samePath(dirname(entry.path), bin, win);
    if (inHexuBin) continue;
    const classified = classifyBinary(entry.path, ctx);
    const removeHint = classified.manualRemove;

    if (entry.name === "paseo" && entry.shadows_hexu) {
      addFinding({
        id: "path.shadowed_paseo",
        category: "path",
        severity: "blocker",
        summary: `Another paseo (${classified.kind}) shadows ${aliasLink} on PATH`,
        detail: `${entry.path} appears earlier on PATH (position ${entry.dir_index + 1}) than ${bin}, so typing "paseo" runs ${entry.path} instead of hexu.`,
        path: entry.path,
        source: classified.kind,
        fixable: false,
        action_id: null,
        manual_command: removeHint ?? `put "${bin}" earlier on PATH or remove "${entry.path}"`,
      });
    } else if (entry.name === "paseo" && classified.kind !== "hexu-managed") {
      addFinding({
        id: "path.extra_paseo",
        category: "path",
        severity: "warning",
        summary: `Another paseo (${classified.kind}) is still present on PATH`,
        detail: `${entry.path} appears later on PATH than ${bin}. Scripts or services using absolute paths may still invoke it.`,
        path: entry.path,
        source: classified.kind,
        fixable: false,
        action_id: null,
        manual_command: removeHint,
      });
    } else if (entry.name === "hexud" && entry.shadows_hexu) {
      addFinding({
        id: "path.shadowed_hexud",
        category: "path",
        severity: "blocker",
        summary: `Another hexud (${classified.kind}) shadows ${paseoLink} on PATH`,
        detail: `${entry.path} appears earlier on PATH than ${bin}, intercepting hexud commands.`,
        path: entry.path,
        source: classified.kind,
        fixable: false,
        action_id: null,
        manual_command: removeHint ?? `put "${bin}" earlier on PATH or remove "${entry.path}"`,
      });
    } else if (entry.name === "hexu" && !samePath(entry.path, join(bin, `hexu${exe}`), win)) {
      addFinding({
        id: entry.shadows_hexu ? "path.shadowed_hexu" : "path.duplicate_hexu",
        category: "path",
        severity: entry.shadows_hexu ? "blocker" : "warning",
        summary: `${entry.shadows_hexu ? "Another hexu shadows" : "Duplicate hexu alongside"} ${join(bin, `hexu${exe}`)}`,
        detail: `${entry.path} (${classified.kind}) is on PATH alongside ${join(bin, `hexu${exe}`)}. Updates may replace one while shells execute the other.`,
        path: entry.path,
        source: classified.kind,
        fixable: false,
        action_id: null,
        manual_command: removeHint,
      });
    } else if (entry.name === "hexu-ui" && entry.shadows_hexu && !win) {
      addFinding({
        id: "path.shadowed_hexu_ui",
        category: "path",
        severity: "warning",
        summary: `Another hexu-ui (${classified.kind}) shadows ${uiLink} on PATH`,
        detail: `${entry.path} appears earlier on PATH than ${bin}.`,
        path: entry.path,
        source: classified.kind,
        fixable: false,
        action_id: null,
        manual_command: removeHint,
      });
    } else if (entry.name === "paseo-bun") {
      addFinding({
        id: "path.paseo_bun_present",
        category: "path",
        severity: "warning",
        summary: `Paseo Bun binary found on PATH (${classified.kind})`,
        detail: `${entry.path} shares ~/.paseo and port 6767 with hexu if started alongside it.`,
        path: entry.path,
        source: classified.kind,
        fixable: false,
        action_id: null,
        manual_command: removeHint,
      });
    }
  }

  // -------------------------------------------------------------------------
  // 2. Check $HEXU_PREFIX installation and $HEXU_PREFIX/bin links
  // -------------------------------------------------------------------------
  if (installedBinary === undefined) {
    addFinding({
      id: "install.missing",
      category: "links",
      severity: "blocker",
      summary: `hexu native release is not installed in ${opt}`,
      detail: `No active hexud release was found under ${opt}. Install it before switching launchers or services.`,
      path: opt,
      source: "hexu",
      fixable: false,
      action_id: null,
      manual_command: "hexu install",
    });
  }

  // Check bin/hexud
  const paseoLinkTarget = launcherTargetIn(paseoLink, ctx);
  const paseoLinkInfo = safeLstat(paseoLink);
  if (paseoLinkTarget === "") {
    const classified = classifyBinary(paseoLink, ctx);
    const writable = isUserWritablePath(paseoLink, ctx);
    const actionId = "links.backup_and_link_hexud";
    const backupPreview = nextBackupPath(paseoLink);
    addFinding(
      {
        id: "links.foreign_hexud",
        category: "links",
        severity: "blocker",
        summary: `${paseoLink} is owned by another installation (${classified.kind})`,
        detail: `hexu refuses to install or update while a non-hexu file occupies ${paseoLink}.`,
        path: paseoLink,
        source: classified.kind,
        fixable: writable,
        action_id: writable ? actionId : null,
        manual_command: writable ? null : `mv "${paseoLink}" "${backupPreview}" && hexu install`,
      },
      writable
        ? {
            id: actionId,
            finding_id: "links.foreign_hexud",
            kind: installedBinary !== undefined ? "backup_and_link" : "backup_file",
            summary:
              installedBinary !== undefined
                ? `Back up ${paseoLink} to ${backupPreview} and link it to ${installedBinary}`
                : `Back up ${paseoLink} to ${backupPreview} so hexu install can proceed`,
            path: paseoLink,
            backup_path: backupPreview,
            interrupts_daemon: false,
            reversible: true,
            apply: () => {
              if (installedBinary !== undefined) {
                const backupPath = backupAndReplaceLink(paseoLink, installedBinary, ctx);
                return { backupPath, detail: `backed up to ${backupPath} and linked to ${installedBinary}` };
              }
              const backupPath = nextBackupPath(paseoLink);
              renameSync(paseoLink, backupPath);
              return { backupPath, detail: `backed up to ${backupPath}; run hexu install to link hexud` };
            },
          }
        : undefined,
    );
  } else if (installedBinary !== undefined && paseoLinkTarget !== installedBinary) {
    const writable = isUserWritablePath(paseoLink, ctx);
    const actionId = "links.relink_hexud";
    const reason = !paseoLinkInfo
      ? "missing"
      : paseoLinkInfo.isSymbolicLink() && !existsSync(paseoLink)
        ? "a broken symlink"
        : "pointing outside the active release";
    addFinding(
      {
        id: "links.stale_hexud",
        category: "links",
        severity: "blocker",
        summary: `${paseoLink} is ${reason}`,
        detail: `Expected ${paseoLink} to point to ${installedBinary}.`,
        path: paseoLink,
        source: "hexu",
        fixable: writable,
        action_id: writable ? actionId : null,
        manual_command: writable ? null : "hexu install",
      },
      writable
        ? {
            id: actionId,
            finding_id: "links.stale_hexud",
            kind: "relink",
            summary: `Link ${paseoLink} to ${installedBinary}`,
            path: paseoLink,
            backup_path: null,
            interrupts_daemon: false,
            reversible: true,
            apply: () => {
              linkBinary(paseoLink, installedBinary, ctx);
              return { backupPath: null, detail: `linked to ${installedBinary}` };
            },
          }
        : undefined,
    );
  }

  // Check bin/paseo (dual-link alias from PR #47)
  const aliasLinkTarget = launcherTargetIn(aliasLink, ctx);
  const aliasLinkInfo = safeLstat(aliasLink);
  if (aliasLinkTarget === "") {
    const classified = classifyBinary(aliasLink, ctx);
    const writable = isUserWritablePath(aliasLink, ctx);
    const canFix = writable && installedBinary !== undefined;
    const actionId = "links.backup_and_link_paseo";
    const backupPreview = nextBackupPath(aliasLink);
    addFinding(
      {
        id: "links.foreign_paseo",
        category: "links",
        severity: "warning",
        summary: `${aliasLink} belongs to another installation (${classified.kind})`,
        detail: `hexu leaves a foreign ${aliasLink} in place so existing setups keep working, which means typing "paseo" still runs the previous installation instead of hexud.`,
        path: aliasLink,
        source: classified.kind,
        fixable: canFix,
        action_id: canFix ? actionId : null,
        manual_command: canFix ? null : `mv "${aliasLink}" "${backupPreview}" && hexu install`,
      },
      canFix
        ? {
            id: actionId,
            finding_id: "links.foreign_paseo",
            kind: "backup_and_link",
            summary: `Back up ${aliasLink} to ${backupPreview} and link it to ${installedBinary}`,
            path: aliasLink,
            backup_path: backupPreview,
            interrupts_daemon: false,
            reversible: true,
            apply: () => {
              const backupPath = backupAndReplaceLink(aliasLink, installedBinary!, ctx);
              return { backupPath, detail: `backed up to ${backupPath} and linked to ${installedBinary}` };
            },
          }
        : undefined,
    );
  } else if (installedBinary !== undefined && aliasLinkTarget !== installedBinary) {
    const writable = isUserWritablePath(aliasLink, ctx);
    const actionId = "links.relink_paseo";
    const reason = !aliasLinkInfo
      ? "missing"
      : aliasLinkInfo.isSymbolicLink() && !existsSync(aliasLink)
        ? "a broken symlink"
        : "pointing outside the active release";
    addFinding(
      {
        id: "links.stale_paseo",
        category: "links",
        severity: "warning",
        summary: `${aliasLink} is ${reason}`,
        detail: `Linking ${aliasLink} to ${installedBinary} lets both "paseo" and "hexud" invoke hexu.`,
        path: aliasLink,
        source: "hexu",
        fixable: writable,
        action_id: writable ? actionId : null,
        manual_command: writable ? null : "hexu install",
      },
      writable
        ? {
            id: actionId,
            finding_id: "links.stale_paseo",
            kind: "relink",
            summary: `Link ${aliasLink} to ${installedBinary}`,
            path: aliasLink,
            backup_path: null,
            interrupts_daemon: false,
            reversible: true,
            apply: () => {
              linkBinary(aliasLink, installedBinary, ctx);
              return { backupPath: null, detail: `linked to ${installedBinary}` };
            },
          }
        : undefined,
    );
  }

  // Check broken symlinks & paseo-bun inside $HEXU_PREFIX/bin
  if (existsSync(bin)) {
    for (const candidate of win ? ["paseo-bun.exe", "paseo-bun.cmd", "paseo.ps1", "hexud.ps1"] : ["paseo-bun"]) {
      const full = join(bin, candidate);
      const info = safeLstat(full);
      if (!info) continue;
      const writable = isUserWritablePath(full, ctx);
      const isBroken = info.isSymbolicLink() && !existsSync(full);
      const actionId = `links.cleanup_${candidate.replace(/[^a-z0-9]/gi, "_")}`;
      const backupPreview = isBroken ? null : nextBackupPath(full);
      addFinding(
        {
          id: isBroken ? "links.broken_symlink" : "links.foreign_shim",
          category: "links",
          severity: "warning",
          summary: isBroken ? `Broken symlink in ${bin}: ${candidate}` : `Conflicting shim/binary in ${bin}: ${candidate}`,
          detail: isBroken
            ? `${full} points to a missing target (${safeReadlink(full) ?? "unknown"}).`
            : `${full} may intercept commands or launch an older Paseo installation.`,
          path: full,
          source: classifyBinary(full, ctx).kind,
          fixable: writable,
          action_id: writable ? actionId : null,
          manual_command: writable ? null : `rm "${full}"`,
        },
        writable
          ? {
              id: actionId,
              finding_id: isBroken ? "links.broken_symlink" : "links.foreign_shim",
              kind: isBroken ? "remove_broken_link" : "backup_file",
              summary: isBroken ? `Remove broken symlink ${full}` : `Back up ${full} to ${backupPreview}`,
              path: full,
              backup_path: backupPreview,
              interrupts_daemon: false,
              reversible: !isBroken,
              apply: () => {
                if (isBroken) {
                  rmSync(full, { force: true });
                  return { backupPath: null, detail: "removed dangling symlink" };
                }
                const backupPath = nextBackupPath(full);
                renameSync(full, backupPath);
                return { backupPath, detail: `backed up to ${backupPath}` };
              },
            }
          : undefined,
      );
    }
  }

  // Check hexu-ui launcher & desktop entry on Linux
  const currentAppImage = join(opt, "current", "hexu-ui.AppImage");
  const expectedUi = existsSync(currentAppImage) ? currentAppImage : join(opt, "current", "hexu-ui");
  if (!win && existsSync(expectedUi)) {
    const uiTarget = safeReadlink(uiLink);
    const uiInfo = safeLstat(uiLink);
    const uiForeign = uiInfo !== undefined && (uiTarget === undefined || !uiTarget.startsWith(opt + "/"));
    const hasDesktopTemplate = releaseDesktopFile(join(opt, "current")) !== undefined;
    const desktopMissing = hasDesktopTemplate && !existsSync(uiEntry);
    const existingDesktop = read(uiEntry);
    const desktopStale =
      hasDesktopTemplate &&
      existingDesktop !== undefined &&
      !desktopExecMatches(existingDesktop, uiLink);
    if (uiForeign) {
      const writable = isUserWritablePath(uiLink, ctx);
      const actionId = "links.backup_and_link_hexu_ui";
      const backupPreview = nextBackupPath(uiLink);
      addFinding(
        {
          id: "links.foreign_hexu_ui",
          category: "links",
          severity: "warning",
          summary: `${uiLink} belongs to another installation`,
          detail: `hexu left ${uiLink} alone; the release's hexu-ui is at ${expectedUi}.`,
          path: uiLink,
          source: classifyBinary(uiLink, ctx).kind,
          fixable: writable,
          action_id: writable ? actionId : null,
          manual_command: writable ? null : `mv "${uiLink}" "${backupPreview}" && hexu install`,
        },
        writable
          ? {
              id: actionId,
              finding_id: "links.foreign_hexu_ui",
              kind: "backup_and_link",
              summary: `Back up ${uiLink} to ${backupPreview} and link it to ${expectedUi}`,
              path: uiLink,
              backup_path: backupPreview,
              interrupts_daemon: false,
              reversible: true,
              apply: () => {
                const backupPath = nextBackupPath(uiLink);
                backupPathEntry(uiLink, backupPath);
                try {
                  linkUiFiles(ctx);
                } catch (error) {
                  rmSync(backupPath, { force: true });
                  throw error;
                }
                return { backupPath, detail: `backed up to ${backupPath} and linked hexu-ui` };
              },
            }
          : undefined,
      );
    } else if (uiTarget !== expectedUi || desktopMissing || desktopStale) {
      const writable = isUserWritablePath(uiLink, ctx) && isUserWritablePath(uiEntry, ctx);
      const actionId = "links.relink_hexu_ui";
      const needsDesktopBackup = desktopStale && existingDesktop !== undefined && !existingDesktop.includes(UI_MARKER);
      const desktopBackupPreview = needsDesktopBackup ? nextBackupPath(uiEntry) : null;
      addFinding(
        {
          id: "links.stale_hexu_ui",
          category: "links",
          severity: "warning",
          summary:
            uiTarget !== expectedUi
              ? `${uiLink} is missing or stale`
              : desktopMissing
                ? `Desktop menu entry missing: ${uiEntry}`
                : `Desktop menu entry ${uiEntry} points outside ${uiLink}`,
          detail: "Relinking hexu-ui updates bin/hexu-ui and share/applications/hexu.desktop to the active release.",
          path: uiTarget !== expectedUi ? uiLink : uiEntry,
          source: "hexu",
          fixable: writable,
          action_id: writable ? actionId : null,
          manual_command: writable ? null : "hexu install",
        },
        writable
          ? {
              id: actionId,
              finding_id: "links.stale_hexu_ui",
              kind: "relink",
              summary: `Update ${uiLink} and desktop menu entry`,
              path: uiTarget !== expectedUi ? uiLink : uiEntry,
              backup_path: desktopBackupPreview,
              interrupts_daemon: false,
              reversible: true,
              apply: () => {
                const backupPath = linkUiFiles(ctx, true);
                return {
                  backupPath,
                  detail: backupPath
                    ? `backed up ${uiEntry} to ${backupPath} and updated hexu-ui link and desktop entry`
                    : "updated hexu-ui link and desktop entry",
                };
              },
            }
          : undefined,
      );
    }
  }

  // -------------------------------------------------------------------------
  // 3. System & package-manager installs (always read-only with manual commands)
  // -------------------------------------------------------------------------
  const checkSystemPackages = () => {
    if (!ctx.probeSystemPackages) return;

    // Arch / AUR (pacman)
    if (ctx.platform === "linux" && existsSync(ctx.systemPaths.pacmanDb)) {
      const res = ctx.runCommand("pacman", ["-Q", ...PACMAN_PACKAGES]);
      for (const line of res.stdout.split("\n")) {
        const pkg = line.trim().split(/\s+/)[0];
        if (!pkg || !PACMAN_PACKAGES.includes(pkg)) continue;
        const isHexu = pkg.startsWith("hexu");
        addFinding({
          id: isHexu ? "packages.pacman_hexu" : "packages.pacman_paseo",
          category: "packages",
          severity: isHexu ? "warning" : "blocker",
          summary: `Arch/AUR package installed: ${pkg}`,
          detail: isHexu
            ? `System package "${pkg}" installs /usr/bin/hexu and /usr/bin/hexud. Running both the system package and a user ${ctx.prefix} hexu installation causes conflicting versions and updates.`
            : `System package "${pkg}" provides another Paseo installation that can shadow or conflict with hexu.`,
          path: "/usr/bin/paseo",
          source: "pacman",
          fixable: false,
          action_id: null,
          manual_command: `sudo pacman -R ${pkg}`,
        });
      }
    }

    // Debian / Ubuntu (dpkg)
    if (ctx.platform === "linux" && existsSync(ctx.systemPaths.dpkgStatus)) {
      const res = ctx.runCommand("dpkg-query", ["-W", "-f=${Status}\t${Package}\n", ...DEB_RPM_PACKAGES]);
      for (const line of res.stdout.split("\n")) {
        const parts = line.trim().split("\t");
        if (parts.length < 2) continue;
        if (!parts[0].includes("install ok installed")) continue;
        const pkg = parts[1].trim();
        addFinding({
          id: "packages.dpkg_paseo",
          category: "packages",
          severity: pkg === "hexu" ? "warning" : "blocker",
          summary: `Debian/Ubuntu package installed: ${pkg}`,
          detail: `System package "${pkg}" can conflict with user-prefix hexu installations.`,
          path: null,
          source: "dpkg",
          fixable: false,
          action_id: null,
          manual_command: `sudo apt remove ${pkg}`,
        });
      }
    }

    // Fedora / RHEL / openSUSE (rpm)
    if (ctx.platform === "linux" && ctx.systemPaths.rpmDbs.some((db) => existsSync(db))) {
      for (const pkg of DEB_RPM_PACKAGES) {
        const res = ctx.runCommand("rpm", ["-q", pkg]);
        if (res.status === 0 && res.stdout.trim()) {
          addFinding({
            id: "packages.rpm_paseo",
            category: "packages",
            severity: pkg === "hexu" ? "warning" : "blocker",
            summary: `RPM package installed: ${pkg}`,
            detail: `System package "${pkg}" can conflict with user-prefix hexu installations.`,
            path: null,
            source: "rpm",
            fixable: false,
            action_id: null,
            manual_command: `sudo dnf remove ${pkg}`,
          });
        }
      }
    }
  };
  checkSystemPackages();

  // Homebrew filesystem check (fast, works on macOS and Linuxbrew)
  for (const root of ctx.systemPaths.homebrewRoots) {
    for (const sub of ["Cellar", "Caskroom"]) {
      for (const name of BREW_NAMES) {
        const pkgDir = join(root, sub, name);
        if (!existsSync(pkgDir)) continue;
        addFinding({
          id: "packages.homebrew",
          category: "packages",
          severity: name === "hexu" ? "warning" : "blocker",
          summary: `Homebrew ${sub === "Caskroom" ? "cask" : "formula"} installed: ${name}`,
          detail: `${pkgDir} provides another Paseo installation that can shadow ${bin}.`,
          path: pkgDir,
          source: "homebrew",
          fixable: false,
          action_id: null,
          manual_command: `brew uninstall ${sub === "Caskroom" ? "--cask " : ""}${name}`,
        });
      }
    }
  }

  // Nix profile check
  for (const nixBin of ctx.systemPaths.nixProfileBins) {
    for (const name of ["paseo", "paseo-bun", "hexud"]) {
      const full = join(nixBin, name);
      if (!safeLstat(full)) continue;
      addFinding({
        id: "packages.nix_profile",
        category: "packages",
        severity: "warning",
        summary: `Nix profile binary found: ${full}`,
        detail: "Nix-managed binaries can shadow ~/.local/bin or keep older Paseo versions active.",
        path: full,
        source: "nix",
        fixable: false,
        action_id: null,
        manual_command: `nix profile remove ${name}`,
      });
    }
  }

  // Flatpak Paseo desktop apps
  for (const flatpakAppDir of ctx.systemPaths.flatpakDirs) {
    for (const appId of safeReaddir(flatpakAppDir)) {
      const lower = appId.toLowerCase();
      if (lower.includes("paseo")) {
        addFinding({
          id: "packages.flatpak_paseo",
          category: "packages",
          severity: "warning",
          summary: `Flatpak Paseo app installed: ${appId}`,
          detail: "The Paseo desktop app can start its own desktop-managed daemon on ~/.paseo.",
          path: join(flatpakAppDir, appId),
          source: "flatpak",
          fixable: false,
          action_id: null,
          manual_command: `flatpak uninstall ${appId}`,
        });
      }
    }
  }

  // npm / bun / pnpm / yarn global @getpaseo/cli checks
  for (const npmRoot of ctx.systemPaths.globalNpmRoots) {
    const pkgDir = join(npmRoot, "@getpaseo", "cli");
    if (!existsSync(pkgDir)) continue;
    const needsSudo = !win && pkgDir.startsWith("/usr/");
    addFinding({
      id: "packages.npm_global",
      category: "packages",
      severity: "warning",
      summary: `Global npm package @getpaseo/cli installed at ${pkgDir}`,
      detail: "Regular Node.js Paseo is still installed globally via npm and can shadow or be launched instead of hexu.",
      path: pkgDir,
      source: "npm-global",
      fixable: false,
      action_id: null,
      manual_command: `${needsSudo ? "sudo " : ""}npm uninstall -g @getpaseo/cli`,
    });
  }

  const bunRoot = ctx.env.BUN_INSTALL?.trim() || join(ctx.homeDir, ".bun");
  const bunGlobalPkg = join(bunRoot, "install", "global", "node_modules", "@getpaseo", "cli");
  if (existsSync(bunGlobalPkg)) {
    addFinding({
      id: "packages.bun_global",
      category: "packages",
      severity: "warning",
      summary: `Global Bun package @getpaseo/cli installed at ${bunGlobalPkg}`,
      detail: "Bun-installed Paseo can shadow ~/.local/bin if ~/.bun/bin appears earlier on PATH.",
      path: bunGlobalPkg,
      source: "bun-global",
      fixable: false,
      action_id: null,
      manual_command: "bun remove -g @getpaseo/cli",
    });
  }

  const pnpmRoots = [
    ...(ctx.env.PNPM_HOME ? [ctx.env.PNPM_HOME] : []),
    join(ctx.xdgDataHome, "pnpm"),
    join(ctx.homeDir, "Library", "pnpm"),
    ...(ctx.env.LOCALAPPDATA ? [join(ctx.env.LOCALAPPDATA, "pnpm")] : []),
  ];
  for (const pnpmRoot of pnpmRoots) {
    const shim = join(pnpmRoot, win ? "paseo.cmd" : "paseo");
    if (!safeLstat(shim)) continue;
    addFinding({
      id: "packages.pnpm_global",
      category: "packages",
      severity: "warning",
      summary: `Global pnpm Paseo shim found at ${shim}`,
      detail: "A pnpm global Paseo shim can shadow hexu or launch Node.js Paseo.",
      path: shim,
      source: "pnpm-global",
      fixable: false,
      action_id: null,
      manual_command: "pnpm remove -g @getpaseo/cli",
    });
  }

  const yarnPkg = join(ctx.xdgConfigHome, "yarn", "global", "node_modules", "@getpaseo", "cli");
  if (existsSync(yarnPkg)) {
    addFinding({
      id: "packages.yarn_global",
      category: "packages",
      severity: "warning",
      summary: `Global Yarn package @getpaseo/cli installed at ${yarnPkg}`,
      detail: "A Yarn global Paseo installation can shadow hexu or launch Node.js Paseo.",
      path: yarnPkg,
      source: "yarn-global",
      fixable: false,
      action_id: null,
      manual_command: "yarn global remove @getpaseo/cli",
    });
  }

  // Version-manager shims (nvm, volta, asdf, mise, nodenv, proto) even when inactive on current PATH
  const vmShimDirs: Array<{ manager: string; dir: string; cmd: string }> = [
    { manager: "volta", dir: join(ctx.homeDir, ".volta", "bin"), cmd: "volta uninstall @getpaseo/cli" },
    { manager: "asdf", dir: join(ctx.homeDir, ".asdf", "shims"), cmd: "npm uninstall -g @getpaseo/cli && asdf reshim nodejs" },
    { manager: "mise", dir: join(ctx.xdgDataHome, "mise", "shims"), cmd: "npm uninstall -g @getpaseo/cli && mise reshim" },
    { manager: "nodenv", dir: join(ctx.homeDir, ".nodenv", "shims"), cmd: "npm uninstall -g @getpaseo/cli && nodenv rehash" },
    { manager: "proto", dir: join(ctx.homeDir, ".proto", "shims"), cmd: "npm uninstall -g @getpaseo/cli" },
  ];
  const nvmVersionsDir = join(ctx.homeDir, ".nvm", "versions", "node");
  if (existsSync(nvmVersionsDir)) {
    for (const ver of safeReaddir(nvmVersionsDir).sort()) {
      vmShimDirs.push({
        manager: "nvm",
        dir: join(nvmVersionsDir, ver, "bin"),
        cmd: `nvm exec ${ver} npm uninstall -g @getpaseo/cli`,
      });
    }
  }
  for (const vm of vmShimDirs) {
    const shim = join(vm.dir, win ? "paseo.cmd" : "paseo");
    if (!safeLstat(shim)) continue;
    // Skip if already reported via PATH scan
    if (pathEntries.some((e) => samePath(e.path, shim, win))) continue;
    addFinding({
      id: "packages.version_manager_shim",
      category: "packages",
      severity: "warning",
      summary: `${vm.manager} Paseo shim found at ${shim}`,
      detail: `When ${vm.manager} activates this environment, ${shim} can shadow hexu.`,
      path: shim,
      source: vm.manager,
      fixable: false,
      action_id: null,
      manual_command: vm.cmd,
    });
  }

  // Windows Scoop / Chocolatey / WinGet checks
  if (win) {
    const scoopShim = join(ctx.homeDir, "scoop", "shims", "paseo.exe");
    if (existsSync(scoopShim)) {
      addFinding({
        id: "packages.scoop",
        category: "packages",
        severity: "warning",
        summary: `Scoop Paseo shim found at ${scoopShim}`,
        detail: "Scoop shims often precede user PATH entries on Windows.",
        path: scoopShim,
        source: "scoop",
        fixable: false,
        action_id: null,
        manual_command: "scoop uninstall paseo",
      });
    }
    if (ctx.env.ProgramData && existsSync(join(ctx.env.ProgramData, "chocolatey", "bin", "paseo.exe"))) {
      addFinding({
        id: "packages.chocolatey",
        category: "packages",
        severity: "warning",
        summary: "Chocolatey Paseo shim found",
        detail: "Chocolatey shims can shadow hexu on Windows.",
        path: join(ctx.env.ProgramData, "chocolatey", "bin", "paseo.exe"),
        source: "chocolatey",
        fixable: false,
        action_id: null,
        manual_command: "choco uninstall paseo",
      });
    }
  }

  // Desktop app detection (Paseo.app / paseo-bun-desktop)
  for (const appDir of ctx.systemPaths.desktopAppDirs) {
    if (!existsSync(appDir)) continue;
    for (const entry of safeReaddir(appDir)) {
      const lower = entry.toLowerCase();
      if (lower === "paseo.app" || lower === "sh.paseo.bun.desktop" || (lower.includes("paseo") && !lower.includes("hexu-ui") && lower.endsWith(".desktop"))) {
        addFinding({
          id: "packages.desktop_app",
          category: "packages",
          severity: "info",
          summary: `Paseo desktop application entry found: ${join(appDir, entry)}`,
          detail: "Opening the Paseo or Paseo Bun desktop app can launch a desktop-managed daemon on ~/.paseo.",
          path: join(appDir, entry),
          source: "desktop-app",
          fixable: false,
          action_id: null,
          manual_command: null,
        });
      }
    }
  }

  // -------------------------------------------------------------------------
  // 4. Shell RC files (read-only)
  // -------------------------------------------------------------------------
  for (const rel of SHELL_RC_FILES) {
    const rcPath = join(ctx.homeDir, rel);
    const info = safeStat(rcPath);
    if (!info || !info.isFile() || info.size > 262_144) continue;
    const text = read(rcPath);
    if (!text) continue;
    const lines = text.split("\n");
    for (let i = 0; i < lines.length; i++) {
      const trimmed = lines[i].trim();
      if (!trimmed || trimmed.startsWith("#")) continue;
      if (/^(?:alias\s+(?:paseo|hexud|hexu)\s*=|(?:function\s+)?(?:paseo|hexud|hexu)\s*\(\)|function\s+(?:paseo|hexud|hexu)\b)/.test(trimmed)) {
        addFinding({
          id: "shell.alias_or_function",
          category: "shell",
          severity: "warning",
          summary: `Shell alias/function overrides paseo or hexu in ${rcPath}:${i + 1}`,
          detail: `Line ${i + 1} (${trimmed.slice(0, 80)}) can override PATH lookups for paseo, hexud, or hexu.`,
          path: `${rcPath}:${i + 1}`,
          source: "shell-rc",
          fixable: false,
          action_id: null,
          manual_command: `review and remove or update line ${i + 1} in "${rcPath}"`,
        });
      } else if (trimmed.includes("paseo-bun")) {
        addFinding({
          id: "shell.legacy_reference",
          category: "shell",
          severity: "warning",
          summary: `Legacy Paseo reference in ${rcPath}:${i + 1}`,
          detail: `Line ${i + 1} references paseo-bun.`,
          path: `${rcPath}:${i + 1}`,
          source: "shell-rc",
          fixable: false,
          action_id: null,
          manual_command: `review line ${i + 1} in "${rcPath}"`,
        });
      } else if (/\b(?:export\s+|set\s+-gx\s+)(?:PASEO_HOME|PASEO_LISTEN|HEXU_PREFIX|HEXUD_DIR)\b/.test(trimmed)) {
        addFinding({
          id: "shell.env_override",
          category: "shell",
          severity: "info",
          summary: `Shell config sets Paseo/hexu environment variable in ${rcPath}:${i + 1}`,
          detail: `Line ${i + 1} (${trimmed.slice(0, 80)}) changes the default home, port, or prefix in interactive shells.`,
          path: `${rcPath}:${i + 1}`,
          source: "shell-rc",
          fixable: false,
          action_id: null,
          manual_command: null,
        });
      }
    }
  }

  // -------------------------------------------------------------------------
  // 5. Running daemon & port conflicts
  // -------------------------------------------------------------------------
  const homeCfg = daemonConfig(ctx.paseoHome);
  const pidLockPath = join(ctx.paseoHome, "paseo.pid");
  const pidLock = parsePidLock(ctx.paseoHome);
  let observed: ReturnType<typeof observeDaemon> | undefined;
  if (installedBinary !== undefined) {
    try {
      observed = ctx.observeDaemonFn(installedBinary, ["--home", ctx.paseoHome]);
    } catch {
      // Fall back to direct PID lock inspection.
    }
  }

  let runningPid: number | null = observed?.daemon.pid ?? null;
  let runningListen: string | null = observed?.daemon.listen ?? null;
  let desktopManaged = observed?.desktop === true;

  if (pidLock) {
    const alive = isLockAlive(pidLock, ctx);
    if (!alive && runningPid === null) {
      const writable = isUserWritablePath(pidLockPath, ctx);
      const actionId = "daemon.remove_stale_pid";
      addFinding(
        {
          id: "daemon.stale_pid_lock",
          category: "daemon",
          severity: "warning",
          summary: `Stale daemon PID lock at ${pidLockPath} (PID ${pidLock.pid} is not running)`,
          detail: "An abandoned paseo.pid file from a crashed process or earlier boot can confuse status checks.",
          path: pidLockPath,
          source: "paseo-home",
          fixable: writable,
          action_id: writable ? actionId : null,
          manual_command: writable ? null : `rm "${pidLockPath}"`,
        },
        writable
          ? {
              id: actionId,
              finding_id: "daemon.stale_pid_lock",
              kind: "remove_stale_pid",
              summary: `Remove stale PID lock ${pidLockPath}`,
              path: pidLockPath,
              backup_path: null,
              interrupts_daemon: false,
              reversible: false,
              apply: () => {
                const current = parsePidLock(ctx.paseoHome);
                if (current && !isLockAlive(current, ctx)) {
                  rmSync(pidLockPath, { force: true });
                  return { backupPath: null, detail: `removed stale paseo.pid (PID ${current.pid})` };
                }
                return { backupPath: null, detail: "paseo.pid already cleared or now owned by a live process" };
              },
            }
          : undefined,
      );
    } else if (alive && runningPid === null) {
      runningPid = pidLock.pid;
      runningListen = pidLock.listen;
      desktopManaged = desktopManaged || pidLock.desktopManaged === true;
    }
  }

  const runningExe = runningPid !== null ? ctx.processExecutableFn(runningPid) : null;
  const runningCmd = runningPid !== null ? ctx.processCmdlineFn(runningPid) : null;
  const runningService = runningPid !== null ? daemonServiceFromCgroup(runningPid, ctx) : null;
  const optReal = safeRealpath(opt) ?? opt;
  const runningInOpt = runningExe !== null && (isUnder(opt, runningExe) || isUnder(optReal, runningExe));
  const activeRelease = currentReleaseName(ctx);
  let runningRelease: string | undefined;
  if (runningInOpt && runningExe) {
    const base = isUnder(optReal, runningExe) ? optReal : opt;
    const rel = runningExe.slice(resolve(base).length + 1).split(/[\\/]/)[0];
    if (rel) runningRelease = rel;
  }

  if (runningPid !== null) {
    if (desktopManaged) {
      addFinding({
        id: "daemon.desktop_managed",
        category: "daemon",
        severity: "blocker",
        summary: `Running daemon (PID ${runningPid}) is managed by the Paseo desktop app`,
        detail: "Stopping it without quitting the Paseo desktop app causes the app to respawn its own daemon. Quit the desktop app before switching.",
        path: ctx.paseoHome,
        source: "desktop-app",
        fixable: false,
        action_id: null,
        manual_command: `quit the Paseo desktop app, then run: hexu start --home "${ctx.paseoHome}"`,
      });
    } else if (!runningInOpt) {
      const runtimeName = classifyDaemonRuntime(runningExe, runningCmd, ctx);
      const selfAncestor = isAncestorOfSelf(runningPid, ctx);
      const canSwitchDirectly =
        options.includeDaemon &&
        installedBinary !== undefined &&
        !selfAncestor &&
        runningService === null &&
        ctx.switchDaemonFn !== undefined;
      const actionId = "daemon.switch_to_hexu";
      const manualCmd = runningService
        ? `systemctl --user ${runningService === HEXU_UNIT ? "restart" : "start"} ${HEXU_UNIT}`
        : `hexu restart --force --home "${ctx.paseoHome}"`;
      addFinding(
        {
          id: "daemon.foreign_running",
          category: "daemon",
          severity: "blocker",
          summary: `Daemon PID ${runningPid} for ${ctx.paseoHome} is running ${runtimeName}`,
          detail: selfAncestor
            ? "Switching the daemon interrupts running agents, and this command is running inside that daemon's process tree. Run the switch from an external terminal."
            : runningService
              ? `This daemon is managed by systemd service ${runningService}. Switching interrupts running agents and active turns.`
              : "Switching from the running daemon to hexu interrupts running agents and in-flight turns (use --include-daemon to switch with hexu migrate).",
          path: runningExe ?? ctx.paseoHome,
          source: runtimeName,
          fixable: canSwitchDirectly,
          action_id: canSwitchDirectly ? actionId : null,
          manual_command: canSwitchDirectly ? null : manualCmd,
        },
        canSwitchDirectly
          ? {
              id: actionId,
              finding_id: "daemon.foreign_running",
              kind: "switch_daemon",
              summary: `Stop ${runtimeName} (PID ${runningPid}) and start hexu on ${ctx.paseoHome} (interrupts active agents)`,
              path: ctx.paseoHome,
              backup_path: null,
              interrupts_daemon: true,
              reversible: false,
              apply: () => {
                ctx.switchDaemonFn!(installedBinary!, ["--home", ctx.paseoHome]);
                return { backupPath: null, detail: `switched daemon on ${ctx.paseoHome} to hexu` };
              },
            }
          : undefined,
      );
    } else if (runningRelease && activeRelease && runningRelease !== activeRelease) {
      addFinding({
        id: "daemon.old_release_running",
        category: "daemon",
        severity: "warning",
        summary: `Running hexu daemon (PID ${runningPid}) uses older release ${runningRelease}`,
        detail: `The active release is ${activeRelease}. Restarting switches the daemon while keeping terminals.`,
        path: runningExe,
        source: "hexu",
        fixable: false,
        action_id: null,
        manual_command: `hexu restart --home "${ctx.paseoHome}"`,
      });
    }

    if (runningListen === null) {
      addFinding({
        id: "daemon.not_ready",
        category: "daemon",
        severity: "warning",
        summary: `Running daemon (PID ${runningPid}) has not published a ready endpoint`,
        detail: `Check logs with "hexu logs --home ${ctx.paseoHome}".`,
        path: ctx.paseoHome,
        source: "daemon",
        fixable: false,
        action_id: null,
        manual_command: `hexu logs --home "${ctx.paseoHome}"`,
      });
    }
  }

  const endpoint = runningListen ?? homeCfg.endpoint;
  const listener = ctx.listenOwnershipFn(endpoint, runningPid, observed?.worker ?? null);
  if (listener === "occupied") {
    addFinding({
      id: "daemon.port_occupied",
      category: "daemon",
      severity: "blocker",
      summary: `Configured daemon port (${endpoint}) is already in use`,
      detail: "Another process is listening on the configured address/port, so hexu cannot bind to it.",
      path: endpoint,
      source: "network",
      fixable: false,
      action_id: null,
      manual_command: `check what listens on ${endpoint}, or test side-by-side with: PASEO_LISTEN=127.0.0.1:6770 hexu start --home ~/.paseo-native`,
    });
  } else if (listener === "unverified") {
    addFinding({
      id: "daemon.listener_unverified",
      category: "daemon",
      severity: "warning",
      summary: `Could not verify all listeners on ${endpoint} belong to this daemon`,
      detail: "Another process may also be listening on the daemon port.",
      path: endpoint,
      source: "network",
      fixable: false,
      action_id: null,
      manual_command: null,
    });
  }

  // Stale Unix socket files when no daemon is running
  if (!win && runningPid === null) {
    const sockDirs: Array<{ dir: string; match: (name: string) => boolean }> = [
      { dir: ctx.paseoHome, match: (name) => name === "daemon.sock" || /^paseo.*\.sock$/i.test(name) },
    ];
    const runtimeDir = ctx.env.XDG_RUNTIME_DIR?.trim();
    if (runtimeDir && existsSync(runtimeDir)) {
      sockDirs.push({ dir: runtimeDir, match: (name) => /^paseo.*\.sock$/i.test(name) });
    }
    for (const item of sockDirs) {
      if (!existsSync(item.dir)) continue;
      for (const entry of safeReaddir(item.dir).sort()) {
        if (!item.match(entry)) continue;
        const full = join(item.dir, entry);
        const info = safeLstat(full);
        if (!info || info.isDirectory()) continue;
        const writable = isUserWritablePath(full, ctx);
        const actionId = `daemon.remove_stale_socket_${entry.replace(/[^a-z0-9]/gi, "_")}`;
        addFinding(
          {
            id: "daemon.stale_socket",
            category: "daemon",
            severity: "warning",
            summary: `Stale Paseo socket file: ${full}`,
            detail: `No daemon is running for ${ctx.paseoHome}, so this leftover socket file can be removed safely.`,
            path: full,
            source: "paseo-home",
            fixable: writable,
            action_id: writable ? actionId : null,
            manual_command: writable ? null : `rm -f "${full}"`,
          },
          writable
            ? {
                id: actionId,
                finding_id: "daemon.stale_socket",
                kind: "remove_stale_socket",
                summary: `Remove stale socket file ${full}`,
                path: full,
                backup_path: null,
                interrupts_daemon: false,
                reversible: false,
                apply: () => {
                  // Re-verify inside the lock that no daemon started between plan and apply.
                  if (installedBinary) {
                    try {
                      const live = ctx.observeDaemonFn(installedBinary, ["--home", ctx.paseoHome]);
                      if (live.daemon.running && live.daemon.pid !== null) {
                        fail("conflict", `refusing to remove socket ${full}: daemon PID ${live.daemon.pid} is now running`);
                      }
                    } catch (error) {
                      if (error && typeof error === "object" && "code" in error && (error as { code?: unknown }).code === "conflict") {
                        throw error;
                      }
                    }
                  }
                  rmSync(full, { force: true });
                  return { backupPath: null, detail: `removed stale socket ${full}` };
                },
              }
            : undefined,
        );
      }
    }
  }

  // Orphaned Paseo processes on Linux (/proc) — read-only warning, never killed automatically
  if (ctx.platform === "linux") {
    const orphans = collectOrphanedPaseoProcesses(ctx, runningPid, observed?.worker ?? null);
    if (orphans.length > 0) {
      const pidList = orphans.map((o) => o.pid).join(",");
      const preview = orphans.map((o) => `PID ${o.pid} (${o.cmdline})`).join("; ");
      addFinding({
        id: "daemon.orphaned_processes",
        category: "daemon",
        severity: "warning",
        summary: `Found ${orphans.length} orphaned Paseo process${orphans.length === 1 ? "" : "es"}: ${orphans.map((o) => `PID ${o.pid}`).join(", ")}`,
        detail: `Processes not tracked by the live daemon PID lock: ${preview}. hexu migrate never kills processes automatically.`,
        path: ctx.systemPaths.procRoot,
        source: "proc",
        fixable: false,
        action_id: null,
        manual_command: `ps -fp ${pidList}`,
      });
    }
  }

  // -------------------------------------------------------------------------
  // 6. Service managers: systemd (Linux), launchd (macOS), Startup/Tasks (Windows)
  // -------------------------------------------------------------------------
  if (ctx.platform === "linux") {
    const userSystemdDir = join(ctx.xdgConfigHome, "systemd", "user");
    const liveSystemd = existsSync(ctx.systemPaths.systemdRuntime);

    // Deduplicate vendor user unit dirs in precedence order (e.g. /etc/systemd/user > /usr/lib/systemd/user > /lib/systemd/user)
    const vendorUserDirs: string[] = [];
    const seenVendorDirs = new Set<string>();
    for (const dir of ctx.systemPaths.systemdUserVendorDirs) {
      if (!existsSync(dir)) continue;
      const key = safeRealpath(dir) ?? resolve(dir);
      if (seenVendorDirs.has(key)) continue;
      seenVendorDirs.add(key);
      vendorUserDirs.push(dir);
    }

    const unitSet = new Set<string>();
    const scanUnitNames = (dir: string) => {
      if (!existsSync(dir)) return;
      for (const entry of safeReaddir(dir)) {
        if (entry === HEXU_UNIT || /paseo.*\.service$/i.test(entry)) unitSet.add(entry);
      }
    };
    scanUnitNames(userSystemdDir);
    for (const vDir of vendorUserDirs) scanUnitNames(vDir);

    const newUnitPath = join(userSystemdDir, HEXU_UNIT);
    const desiredExec = targetSystemdExec(ctx);

    /** The unit file and its drop-ins. Returns null for a masked unit. */
    const unitFiles = (unit: string): { baseUnitFile: string; isVendorBase: boolean; filesToRead: string[] } | null => {
      const userUnitFile = join(userSystemdDir, unit);
      const userUnitInfo = safeLstat(userUnitFile);
      // Skip units masked to /dev/null in ~/.config/systemd/user/
      if (userUnitInfo && userUnitInfo.isSymbolicLink() && safeReadlink(userUnitFile) === "/dev/null") return null;

      // Resolve highest-precedence base unit file: user > /etc/systemd/user > /usr/lib/systemd/user > /lib/systemd/user
      let baseUnitFile: string | null = null;
      let isVendorBase = false;
      if (userUnitInfo) {
        baseUnitFile = userUnitFile;
      } else {
        for (const vDir of vendorUserDirs) {
          const candidate = join(vDir, unit);
          const info = safeLstat(candidate);
          if (!info) continue;
          if (info.isSymbolicLink() && safeReadlink(candidate) === "/dev/null") return null;
          baseUnitFile = candidate;
          isVendorBase = true;
          break;
        }
      }
      if (!baseUnitFile) return null;

      // Collect drop-ins across directories (lowest precedence to highest so higher overrides same-named .conf)
      const dropInMap = new Map<string, string>();
      const dirsLowToHigh = [...vendorUserDirs].reverse();
      dirsLowToHigh.push(userSystemdDir);
      for (const dir of dirsLowToHigh) {
        const dropInDir = join(dir, `${unit}.d`);
        if (!existsSync(dropInDir)) continue;
        for (const conf of safeReaddir(dropInDir).sort()) {
          if (conf.endsWith(".conf")) dropInMap.set(conf, join(dropInDir, conf));
        }
      }

      const filesToRead = [baseUnitFile];
      for (const confName of Array.from(dropInMap.keys()).sort()) {
        filesToRead.push(dropInMap.get(confName)!);
      }
      return { baseUnitFile, isVendorBase, filesToRead };
    };

    const unitState = (action: string, unit: string): string | null => {
      if (!liveSystemd || !ctx.probeSystemPackages) return null;
      return ctx.runCommand("systemctl", ["--user", action, unit]).stdout.trim().split("\n")[0]?.trim() || null;
    };
    const units = Array.from(unitSet).sort().flatMap((unit) => {
      const found = unitFiles(unit);
      return found ? [{ unit, ...found, enabled: unitState("is-enabled", unit), active: unitState("is-active", unit) }] : [];
    });
    const enabledUnits = units.filter((u) => u.enabled === "enabled").map((u) => u.unit);

    // Another unit that runs Paseo is replaced only while there is no hexu.service.
    const rank = (u: (typeof units)[number]) =>
      (u.enabled === "enabled" ? 4 : 0) + (u.active === "active" ? 2 : 0) + (u.unit === PASEO_UNIT ? 1 : 0);
    const replaced = unitSet.has(HEXU_UNIT)
      ? undefined
      : units
          .filter((u) => u.filesToRead.some((file) => /^\s*ExecStart\s*=.*paseo/im.test(read(file) ?? "")))
          .sort((a, b) => rank(b) - rank(a))[0]?.unit;

    for (const { unit, baseUnitFile, isVendorBase, filesToRead, enabled, active } of units) {
      const own = unit === HEXU_UNIT;
      const effective = parseEffectiveSystemdExec(filesToRead);
      if (unit === replaced) {
        const rewritable = effective !== null && rewriteSystemdExecStart(effective.value, desiredExec) !== null;
        const canFix = rewritable && installedBinary !== undefined && isUserWritablePath(newUnitPath, ctx);
        const actionId = `service.take_over_${unit.replace(/[^a-z0-9]/gi, "_")}`;
        addFinding(
          {
            id: "service.paseo_unit",
            category: "service",
            severity: "warning",
            summary: `${unit} runs Paseo, and hexu uses ${HEXU_UNIT}`,
            detail: `${active ?? "unknown"}, ${enabled ?? "unknown"}. Current ExecStart=${effective?.value ?? ""}. ${HEXU_UNIT} takes over its settings. Starting either unit ends the other, so upstream Paseo can be started again.`,
            path: effective?.file ?? baseUnitFile,
            source: "systemd-user",
            fixable: canFix,
            action_id: canFix ? actionId : null,
            manual_command: rewritable ? null : `systemctl --user disable ${unit} && hexu service install`,
          },
          canFix
            ? {
                id: actionId,
                finding_id: "service.paseo_unit",
                kind: "take_over_systemd",
                summary: `Create ${HEXU_UNIT} from ${unit}`,
                path: baseUnitFile,
                backup_path: null,
                interrupts_daemon: false,
                reversible: true,
                apply: () => {
                  takeOverUnit(ctx, unit, enabled === "enabled", takeOverFiles(unit, filesToRead, newUnitPath, desiredExec));
                  return { backupPath: null, detail: `created ${newUnitPath}` };
                },
              }
            : undefined,
        );
        if (canFix && active === "active") {
          if (!options.includeDaemon || isAncestorOfSelf(runningPid ?? 0, ctx)) {
            addManual(`systemctl --user start ${HEXU_UNIT}`);
          } else {
            actions.push({
              id: "service.start_hexu_service",
              finding_id: "service.paseo_unit",
              kind: "start_systemd_user",
              summary: `Start ${HEXU_UNIT} in place of ${unit} (interrupts active agents)`,
              path: baseUnitFile,
              backup_path: null,
              interrupts_daemon: true,
              reversible: false,
              apply: () => {
                const res = ctx.runCommand("systemctl", ["--user", "start", HEXU_UNIT]);
                if (res.status !== 0) fail("daemon", `systemctl --user start ${HEXU_UNIT} failed: ${res.stderr.trim()}`);
                return { backupPath: null, detail: `started ${HEXU_UNIT}` };
              },
            });
          }
        }
      }
      if (own && effective) {
        const pointsToHexu = isTargetSystemdExec(effective.value, ctx);
        if (!pointsToHexu) {
          const rewrittenPreview = rewriteSystemdExecStart(effective.value, desiredExec);
          const effectiveIsUserOwned = isUnder(userSystemdDir, effective.file);

          if (!effectiveIsUserOwned && isVendorBase) {
            // Vendor/package-installed user unit: NEVER edit /usr/lib, /lib, or /etc; write user drop-in zz-hexu.conf!
            const overridePath = join(userSystemdDir, `${unit}.d`, SYSTEMD_OVERRIDE_FILE);
            const writable = isUserWritablePath(overridePath, ctx);
            const canFix = writable && installedBinary !== undefined && rewrittenPreview !== null;
            const actionId = `service.override_vendor_systemd_${unit.replace(/[^a-z0-9]/gi, "_")}`;
            const existingOverride = safeLstat(overridePath) !== undefined;
            const backupPreview = existingOverride ? nextBackupPath(overridePath) : null;
            addFinding(
              {
                id: "service.stale_systemd_vendor_user",
                category: "service",
                severity: "blocker",
                summary: `Vendor systemd user service ${unit} (${effective.file}) runs another Paseo installation`,
                detail: `${effective.file} sets ExecStart=${effective.value}. Override it safely in ${overridePath} instead of editing vendor files.`,
                path: effective.file,
                source: "systemd-user-vendor",
                fixable: canFix,
                action_id: canFix ? actionId : null,
                manual_command: canFix
                  ? null
                  : `create "${overridePath}" with [Service]\\nExecStart=\\nExecStart=${desiredExec} daemon run --home ${ctx.paseoHome}, then run: systemctl --user daemon-reload && systemctl --user restart ${unit}`,
              },
              canFix
                ? {
                    id: actionId,
                    finding_id: "service.stale_systemd_vendor_user",
                    kind: "override_systemd_vendor_user",
                    summary: existingOverride
                      ? `Back up ${overridePath} to ${backupPreview}, write drop-in overriding ${unit} to ${desiredExec}, and run systemctl --user daemon-reload`
                      : `Create drop-in ${overridePath} overriding ${unit} to ${desiredExec} and run systemctl --user daemon-reload`,
                    path: overridePath,
                    backup_path: backupPreview,
                    interrupts_daemon: false,
                    reversible: true,
                    apply: () => {
                      const rewritten = rewriteSystemdExecStart(effective.value, desiredExec);
                      if (!rewritten) fail("io", `could not rewrite ExecStart from ${effective.file}`);
                      const homeArg = samePath(ctx.paseoHome, join(ctx.homeDir, ".paseo"), false)
                        ? "%h/.paseo"
                        : systemdQuoteIfNeeded(ctx.paseoHome);
                      const execReload = `${systemdQuoteIfNeeded(desiredExec)} daemon restart --home ${homeArg}`;
                      mkdirSync(dirname(overridePath), { recursive: true });
                      let backupPath: string | null = null;
                      if (safeLstat(overridePath)) {
                        const prev = readFileSync(overridePath, "utf8");
                        backupPath = nextBackupPath(overridePath);
                        replaceFile(backupPath, prev, 0o600);
                      }
                      replaceFile(overridePath, renderSystemdDropIn(rewritten, execReload), 0o600);
                      let reloadNote = `wrote ${overridePath}`;
                      if (liveSystemd) {
                        const reload = ctx.runCommand("systemctl", ["--user", "daemon-reload"]);
                        reloadNote =
                          reload.status === 0
                            ? `wrote ${overridePath} and ran systemctl --user daemon-reload`
                            : `wrote ${overridePath} (systemctl --user daemon-reload unavailable; run it manually)`;
                      }
                      return { backupPath, detail: `${reloadNote}; restart with: systemctl --user restart ${unit}` };
                    },
                  }
                : undefined,
            );
            if (!options.includeDaemon) {
              addManual(`systemctl --user restart ${unit}`);
            } else if (canFix && runningService === unit && !isAncestorOfSelf(runningPid ?? 0, ctx)) {
              const restartActionId = `service.restart_systemd_${unit.replace(/[^a-z0-9]/gi, "_")}`;
              addFinding(
                {
                  id: "service.restart_needed",
                  category: "service",
                  severity: "warning",
                  summary: `systemd user service ${unit} needs restart after drop-in override`,
                  detail: `Restarting ${unit} interrupts running agents and active turns.`,
                  path: overridePath,
                  source: "systemd-user",
                  fixable: true,
                  action_id: restartActionId,
                  manual_command: null,
                },
                {
                  id: restartActionId,
                  finding_id: "service.restart_needed",
                  kind: "restart_systemd_user",
                  summary: `Restart systemd user service ${unit} (interrupts active agents)`,
                  path: overridePath,
                  backup_path: null,
                  interrupts_daemon: true,
                  reversible: false,
                  apply: () => {
                    const res = ctx.runCommand("systemctl", ["--user", "restart", "--", unit]);
                    if (res.status !== 0) fail("daemon", `systemctl --user restart ${unit} failed: ${res.stderr.trim()}`);
                    return { backupPath: null, detail: `restarted ${unit}` };
                  },
                },
              );
            }
          } else {
            const writable = isUserWritablePath(effective.file, ctx);
            const canFix = writable && installedBinary !== undefined && rewrittenPreview !== null;
            const actionId = `service.update_systemd_${unit.replace(/[^a-z0-9]/gi, "_")}`;
            const backupPreview = nextBackupPath(effective.file);
            addFinding(
              {
                id: "service.stale_systemd_user",
                category: "service",
                severity: "blocker",
                summary: `systemd user service ${unit} runs another Paseo installation`,
                detail: `${effective.file} sets ExecStart=${effective.value}. It should invoke ${desiredExec}.`,
                path: effective.file,
                source: "systemd-user",
                fixable: canFix,
                action_id: canFix ? actionId : null,
                manual_command: canFix
                  ? null
                  : `update ExecStart in "${effective.file}" to "${desiredExec} daemon run --home ${ctx.paseoHome}", then run: systemctl --user daemon-reload && systemctl --user restart ${unit}`,
              },
              canFix
                ? {
                    id: actionId,
                    finding_id: "service.stale_systemd_user",
                    kind: "update_systemd_user",
                    summary: `Back up ${effective.file} to ${backupPreview}, point ExecStart at ${desiredExec}, and run systemctl --user daemon-reload`,
                    path: effective.file,
                    backup_path: backupPreview,
                    interrupts_daemon: false,
                    reversible: true,
                    apply: () => {
                      const before = readFileSync(effective.file, "utf8");
                      const rewrittenContent = updateSystemdFileContent(before, desiredExec);
                      if (!rewrittenContent) fail("io", `could not rewrite ExecStart in ${effective.file}`);
                      const updated =
                        parseEffectiveSystemdKillMode(filesToRead) === "process"
                          ? rewrittenContent
                          : upsertSystemdKillModeProcess(rewrittenContent);
                      const backupPath = nextBackupPath(effective.file);
                      replaceFile(backupPath, before, 0o600);
                      replaceFile(effective.file, updated, 0o600);
                      let reloadNote = "updated ExecStart";
                      if (liveSystemd) {
                        const reload = ctx.runCommand("systemctl", ["--user", "daemon-reload"]);
                        reloadNote =
                          reload.status === 0
                            ? "updated ExecStart and ran systemctl --user daemon-reload"
                            : "updated ExecStart (systemctl --user daemon-reload unavailable; run it manually)";
                      }
                      return { backupPath, detail: `${reloadNote}; restart with: systemctl --user restart ${unit}` };
                    },
                  }
                : undefined,
            );
            // Always remind user how to restart the service unless --include-daemon will do it
            if (!options.includeDaemon) {
              addManual(`systemctl --user restart ${unit}`);
            } else if (canFix && runningService === unit && !isAncestorOfSelf(runningPid ?? 0, ctx)) {
              const restartActionId = `service.restart_systemd_${unit.replace(/[^a-z0-9]/gi, "_")}`;
              addFinding(
                {
                  id: "service.restart_needed",
                  category: "service",
                  severity: "warning",
                  summary: `systemd user service ${unit} needs restart after ExecStart update`,
                  detail: `Restarting ${unit} interrupts running agents and active turns.`,
                  path: effective.file,
                  source: "systemd-user",
                  fixable: true,
                  action_id: restartActionId,
                  manual_command: null,
                },
                {
                  id: restartActionId,
                  finding_id: "service.restart_needed",
                  kind: "restart_systemd_user",
                  summary: `Restart systemd user service ${unit} (interrupts active agents)`,
                  path: effective.file,
                  backup_path: null,
                  interrupts_daemon: true,
                  reversible: false,
                  apply: () => {
                    const res = ctx.runCommand("systemctl", ["--user", "restart", "--", unit]);
                    if (res.status !== 0) fail("daemon", `systemctl --user restart ${unit} failed: ${res.stderr.trim()}`);
                    return { backupPath: null, detail: `restarted ${unit}` };
                  },
                },
              );
            }
          }
        }
      }

      // Check KillMode: control-group (default) kills detached agent processes and terminals on service restart.
      const effectiveKillMode = parseEffectiveSystemdKillMode(filesToRead);
      const alreadySettingKillModeInExecFix =
        effective !== null && !isTargetSystemdExec(effective.value, ctx);
      if (own && effectiveKillMode !== "process" && !alreadySettingKillModeInExecFix) {
        const killModeDropInPath = join(userSystemdDir, `${unit}.d`, "zz-hexu-killmode.conf");
        const targetIsUserUnit = isUnder(userSystemdDir, baseUnitFile);
        const editTarget = targetIsUserUnit ? baseUnitFile : killModeDropInPath;
        const writable = isUserWritablePath(editTarget, ctx);
        const actionId = `service.killmode_systemd_${unit.replace(/[^a-z0-9]/gi, "_")}`;
        const existingTarget = safeLstat(editTarget) !== undefined;
        const backupPreview = existingTarget ? nextBackupPath(editTarget) : null;
        addFinding(
          {
            id: "service.systemd_kill_mode",
            category: "service",
            severity: "warning",
            summary: `systemd user service ${unit} uses KillMode=${effectiveKillMode ?? "control-group"} instead of KillMode=process`,
            detail:
              "With KillMode=control-group, restarting the service kills detached running agent processes and terminal workers in its cgroup. Set KillMode=process so agents and terminals survive updates.",
            path: editTarget,
            source: "systemd-user",
            fixable: writable,
            action_id: writable ? actionId : null,
            manual_command: writable
              ? null
              : `add KillMode=process under [Service] in "${editTarget}" and run: systemctl --user daemon-reload`,
          },
          writable
            ? {
                id: actionId,
                finding_id: "service.systemd_kill_mode",
                kind: "update_systemd_kill_mode",
                summary: targetIsUserUnit
                  ? `Set KillMode=process in ${editTarget} (backup ${backupPreview}) and run systemctl --user daemon-reload`
                  : `Create drop-in ${editTarget} setting KillMode=process and run systemctl --user daemon-reload`,
                path: editTarget,
                backup_path: backupPreview,
                interrupts_daemon: false,
                reversible: true,
                apply: () => {
                  mkdirSync(dirname(editTarget), { recursive: true });
                  let backupPath: string | null = null;
                  if (targetIsUserUnit) {
                    const before = readFileSync(editTarget, "utf8");
                    backupPath = nextBackupPath(editTarget);
                    replaceFile(backupPath, before, 0o600);
                    replaceFile(editTarget, upsertSystemdKillModeProcess(before), 0o600);
                  } else {
                    if (safeLstat(editTarget)) {
                      const prev = readFileSync(editTarget, "utf8");
                      backupPath = nextBackupPath(editTarget);
                      replaceFile(backupPath, prev, 0o600);
                    }
                    replaceFile(editTarget, renderSystemdKillModeDropIn(), 0o600);
                  }
                  let reloadNote = "set KillMode=process";
                  if (liveSystemd) {
                    const reload = ctx.runCommand("systemctl", ["--user", "daemon-reload"]);
                    reloadNote =
                      reload.status === 0
                        ? "set KillMode=process and ran systemctl --user daemon-reload"
                        : "set KillMode=process (systemctl --user daemon-reload unavailable; run it manually)";
                  }
                  return { backupPath, detail: reloadNote };
                },
              }
            : undefined,
        );
      }

      // Check AssertPathIsMountPoint= paths in unit and drop-ins
      for (const mp of parseAssertMountPoints(filesToRead, ctx.homeDir)) {
        if (!existsSync(mp)) {
          addFinding({
            id: "service.systemd_mount_missing",
            category: "service",
            severity: "warning",
            summary: `${unit} requires mount point ${mp}, which does not exist`,
            detail: `AssertPathIsMountPoint=${mp} will prevent ${unit} from starting until the directory exists and is mounted.`,
            path: mp,
            source: "systemd-user",
            fixable: false,
            action_id: null,
            manual_command: `mount "${mp}" or update AssertPathIsMountPoint= in ${unit}`,
          });
        } else if (!isPathMounted(mp, ctx.systemPaths.mountsFile)) {
          addFinding({
            id: "service.systemd_mount_not_mounted",
            category: "service",
            severity: "warning",
            summary: `${unit} requires mount point ${mp}, which is not currently mounted`,
            detail: `AssertPathIsMountPoint=${mp} will prevent ${unit} from starting until the filesystem is mounted.`,
            path: mp,
            source: "systemd-user",
            fixable: false,
            action_id: null,
            manual_command: `mount "${mp}"`,
          });
        }
      }

      // Check NeedDaemonReload, is-enabled, and is-active if systemd is live
      if (liveSystemd && ctx.probeSystemPackages) {
        const show = ctx.runCommand("systemctl", ["--user", "show", "-p", "NeedDaemonReload", "--value", unit]);
        if (show.status === 0 && show.stdout.trim() === "yes") {
          const actionId = `service.daemon_reload_${unit.replace(/[^a-z0-9]/gi, "_")}`;
          addFinding(
            {
              id: "service.need_daemon_reload",
              category: "service",
              severity: "warning",
              summary: `systemd user unit ${unit} changed on disk and needs daemon-reload`,
              detail: "systemd is still using the cached unit definition until daemon-reload runs.",
              path: baseUnitFile,
              source: "systemd-user",
              fixable: true,
              action_id: actionId,
              manual_command: null,
            },
            {
              id: actionId,
              finding_id: "service.need_daemon_reload",
              kind: "systemd_daemon_reload",
              summary: "Run systemctl --user daemon-reload",
              path: baseUnitFile,
              backup_path: null,
              interrupts_daemon: false,
              reversible: true,
              apply: () => {
                const res = ctx.runCommand("systemctl", ["--user", "daemon-reload"]);
                if (res.status !== 0) fail("io", `systemctl --user daemon-reload failed: ${res.stderr.trim()}`);
                return { backupPath: null, detail: "ran systemctl --user daemon-reload" };
              },
            },
          );
        }

        if (active === "failed") {
          addFinding({
            id: "service.systemd_unit_failed",
            category: "service",
            severity: "warning",
            summary: `systemd user service ${unit} is in a failed state`,
            detail: `Inspect status and logs for ${unit} to see why it failed before restarting.`,
            path: baseUnitFile,
            source: "systemd-user",
            fixable: false,
            action_id: null,
            manual_command: `systemctl --user status ${unit} && journalctl --user -u ${unit} -n 50 --no-pager`,
          });
        }
      }
    }

    if (units.some((u) => u.unit === HEXU_UNIT && u.enabled === "disabled")) {
      addFinding({
        id: "service.systemd_unit_disabled",
        category: "service",
        severity: "info",
        summary: `systemd user service ${HEXU_UNIT} is disabled`,
        detail: `${HEXU_UNIT} exists but is not enabled, so it will not start automatically on login.`,
        path: newUnitPath,
        source: "systemd-user",
        fixable: false,
        action_id: null,
        manual_command: `systemctl --user enable ${HEXU_UNIT}`,
      });
    }
    if (enabledUnits.length > 1) {
      addFinding({
        id: "service.conflicting_systemd_units",
        category: "service",
        severity: "blocker",
        summary: `Multiple Paseo systemd user services enabled: ${enabledUnits.join(", ")}`,
        detail: "They start two daemons for one home and port. Keep one of them enabled.",
        path: userSystemdDir,
        source: "systemd-user",
        fixable: false,
        action_id: null,
        manual_command: `systemctl --user disable ${enabledUnits.find((unit) => unit !== HEXU_UNIT && unit !== replaced)}`,
      });
    }

    // Check systemd user linger when a Paseo user service starts on login
    if (enabledUnits.length > 0) {
      const user = ctx.env.USER?.trim() || ctx.env.LOGNAME?.trim();
      if (user) {
        const lingerRes = ctx.runCommand("loginctl", ["show-user", user, "-p", "Linger", "--value"]);
        if (lingerRes.status === 0 && lingerRes.stdout.trim().toLowerCase() === "no") {
          addFinding({
            id: "service.systemd_linger_disabled",
            category: "service",
            severity: "warning",
            summary: `systemd user linger is disabled for ${user}`,
            detail: `Without linger, systemd stops ${enabledUnits.join(", ")} when you log out.`,
            path: null,
            source: "loginctl",
            fixable: false,
            action_id: null,
            manual_command: `loginctl enable-linger ${user}`,
          });
        }
      }
    }

    // Offer opt-in user service creation when NO Paseo user systemd unit exists on a live user systemd host
    if (units.length === 0 && liveSystemd && ctx.probeSystemPackages) {
      const userMgr = ctx.runCommand("systemctl", ["--user", "show-environment"]);
      if (userMgr.status === 0) {
        const alreadyExists = safeLstat(newUnitPath) !== undefined;
        const canInstall =
          Boolean(options.installService) &&
          !alreadyExists &&
          installedBinary !== undefined &&
          isUserWritablePath(newUnitPath, ctx);
        const actionId = "service.install_systemd_user";
        addFinding(
          {
            id: "service.no_systemd_user_unit",
            category: "service",
            severity: "info",
            summary: `No systemd user service (${HEXU_UNIT}) is installed`,
            detail: options.installService
              ? `Will create and enable ${newUnitPath} pointing to ${desiredExec} (without starting it unless --include-daemon is passed and confirmed).`
              : `Without a user service, the daemon will not auto-start on login (you can still run "hexu start" manually, or pass --install-service to create and enable ${newUnitPath}).`,
            path: newUnitPath,
            source: "systemd-user",
            fixable: canInstall,
            action_id: canInstall ? actionId : null,
            manual_command: canInstall ? null : "hexu migrate --install-service --fix",
          },
          canInstall
            ? {
                id: actionId,
                finding_id: "service.no_systemd_user_unit",
                kind: "install_systemd_user",
                summary: `Create ${newUnitPath} pointing to ${desiredExec}, reload systemd, and enable ${HEXU_UNIT}`,
                path: newUnitPath,
                backup_path: null,
                interrupts_daemon: false,
                reversible: true,
                apply: () => {
                  if (safeLstat(newUnitPath)) {
                    fail("conflict", `refusing to overwrite existing unit ${newUnitPath}`);
                  }
                  mkdirSync(userSystemdDir, { recursive: true });
                  replaceFile(newUnitPath, renderNewSystemdUserUnit(ctx, userMgr.stdout), 0o600);
                  const reload = ctx.runCommand("systemctl", ["--user", "daemon-reload"]);
                  if (reload.status !== 0) {
                    rmSync(newUnitPath, { force: true });
                    fail("io", `systemctl --user daemon-reload failed: ${reload.stderr.trim()}`);
                  }
                  const enable = ctx.runCommand("systemctl", ["--user", "enable", HEXU_UNIT]);
                  if (enable.status !== 0) {
                    rmSync(newUnitPath, { force: true });
                    ctx.runCommand("systemctl", ["--user", "daemon-reload"]);
                    fail("io", `systemctl --user enable ${HEXU_UNIT} failed: ${enable.stderr.trim()}`);
                  }
                  return {
                    backupPath: null,
                    detail: `created ${newUnitPath}, ran daemon-reload and enabled it (start with: systemctl --user start ${HEXU_UNIT})`,
                  };
                },
              }
            : undefined,
        );
        if (canInstall && options.includeDaemon && runningPid === null) {
          const startActionId = "service.start_systemd_user";
          addFinding(
            {
              id: "service.start_new_systemd_user",
              category: "service",
              severity: "info",
              summary: `Start newly installed ${HEXU_UNIT} user unit`,
              detail: `Starts ${HEXU_UNIT} via systemctl --user start ${HEXU_UNIT}.`,
              path: newUnitPath,
              source: "systemd-user",
              fixable: true,
              action_id: startActionId,
              manual_command: null,
            },
            {
              id: startActionId,
              finding_id: "service.start_new_systemd_user",
              kind: "start_systemd_user",
              summary: `Start ${HEXU_UNIT} via systemctl --user start ${HEXU_UNIT}`,
              path: newUnitPath,
              backup_path: null,
              interrupts_daemon: true,
              reversible: false,
              apply: () => {
                const res = ctx.runCommand("systemctl", ["--user", "start", HEXU_UNIT]);
                if (res.status !== 0) fail("daemon", `systemctl --user start ${HEXU_UNIT} failed: ${res.stderr.trim()}`);
                return { backupPath: null, detail: `started ${HEXU_UNIT}` };
              },
            },
          );
        }
      }
    }

    // Warn when user has both hexu.service and custom hexu config resource limits
    if (units.some((u) => u.unit === HEXU_UNIT) && existsSync(ctx.hexuConfigPath)) {
      let hexuCfg: Record<string, string> = {};
      try {
        hexuCfg = JSON.parse(readFileSync(ctx.hexuConfigPath, "utf8")) as Record<string, string>;
      } catch {
        // Invalid hexu config is reported separately.
      }
      if (Object.keys(hexuCfg).length > 0) {
        addFinding({
          id: "service.systemd_vs_hexu_config",
          category: "service",
          severity: "info",
          summary: `hexu config limits in ${ctx.hexuConfigPath} do not apply to systemd user services`,
          detail: `Detected ${HEXU_UNIT}. Set MemoryMax/CPUQuota/BindPaths in a systemd drop-in instead, or stop using the service and start via "hexu start".`,
          path: ctx.hexuConfigPath,
          source: "systemd-user",
          fixable: false,
          action_id: null,
          manual_command: null,
        });
      }
    }

    // XDG autostart entries (~/.config/autostart and /etc/xdg/autostart)
    const userAutostartDir = join(ctx.xdgConfigHome, "autostart");
    const hiddenAutostarts = new Set<string>();
    if (existsSync(userAutostartDir)) {
      for (const entry of safeReaddir(userAutostartDir).sort()) {
        const lower = entry.toLowerCase();
        if (!lower.includes("paseo") || lower.includes("hexu") || !lower.endsWith(".desktop")) continue;
        const full = join(userAutostartDir, entry);
        const content = read(full);
        if (content === undefined) continue;
        if (isDesktopEntryHidden(content)) {
          hiddenAutostarts.add(entry);
          continue;
        }
        const writable = isUserWritablePath(full, ctx);
        const actionId = `service.disable_autostart_${entry.replace(/[^a-z0-9]/gi, "_")}`;
        const backupPreview = nextBackupPath(full);
        addFinding(
          {
            id: "service.xdg_autostart_paseo",
            category: "service",
            severity: "warning",
            summary: `XDG autostart entry launches Paseo on login: ${full}`,
            detail: "An older Paseo or Paseo Bun desktop autostart entry can start a competing daemon on port 6767 on login.",
            path: full,
            source: "xdg-autostart",
            fixable: writable,
            action_id: writable ? actionId : null,
            manual_command: writable ? null : `add Hidden=true to "${full}"`,
          },
          writable
            ? {
                id: actionId,
                finding_id: "service.xdg_autostart_paseo",
                kind: "disable_xdg_autostart",
                summary: `Back up ${full} to ${backupPreview} and disable it with Hidden=true`,
                path: full,
                backup_path: backupPreview,
                interrupts_daemon: false,
                reversible: true,
                apply: () => {
                  const before = readFileSync(full, "utf8");
                  const backupPath = nextBackupPath(full);
                  replaceFile(backupPath, before, 0o600);
                  replaceFile(full, disableDesktopEntryContent(before), 0o600);
                  return { backupPath, detail: `backed up to ${backupPath} and set Hidden=true` };
                },
              }
            : undefined,
        );
      }
    }
    for (const sysAutoDir of ctx.systemPaths.xdgAutostartSystemDirs) {
      if (!existsSync(sysAutoDir)) continue;
      for (const entry of safeReaddir(sysAutoDir).sort()) {
        const lower = entry.toLowerCase();
        if (!lower.includes("paseo") || lower.includes("hexu") || !lower.endsWith(".desktop")) continue;
        if (hiddenAutostarts.has(entry)) continue;
        const full = join(sysAutoDir, entry);
        addFinding({
          id: "service.xdg_autostart_system",
          category: "service",
          severity: "warning",
          summary: `System XDG autostart entry launches Paseo on login: ${full}`,
          detail: "A system-wide Paseo autostart entry can start a competing daemon on login. Override it in ~/.config/autostart with Hidden=true.",
          path: full,
          source: "xdg-autostart-system",
          fixable: false,
          action_id: null,
          manual_command: `mkdir -p "${userAutostartDir}" && printf '[Desktop Entry]\\nHidden=true\\n' > "${join(userAutostartDir, entry)}"`,
        });
      }
    }

    // System-wide systemd units (read-only!)
    for (const sysDir of ctx.systemPaths.systemdSystemDirs) {
      if (!existsSync(sysDir)) continue;
      for (const entry of safeReaddir(sysDir)) {
        if (!/paseo.*\.service$/i.test(entry)) continue;
        const full = join(sysDir, entry);
        addFinding({
          id: "service.systemd_system_unit",
          category: "service",
          severity: "warning",
          summary: `System-wide systemd unit found: ${full}`,
          detail: "A system-level Paseo service can conflict on port 6767 or run an older Paseo binary. hexu never modifies root-owned units.",
          path: full,
          source: "systemd-system",
          fixable: false,
          action_id: null,
          manual_command: `sudo systemctl disable --now ${entry}`,
        });
      }
    }
  }

  // User crontab check on Linux/macOS (read-only)
  if (!win && ctx.probeSystemPackages && findOnPath("crontab", ctx)) {
    const cron = ctx.runCommand("crontab", ["-l"]);
    if (cron.status === 0 && cron.stdout.trim()) {
      const matchingLines: string[] = [];
      for (const line of cron.stdout.split("\n")) {
        const trimmed = line.trim();
        if (!trimmed || trimmed.startsWith("#")) continue;
        if (findOldPaseoReferencesInText(trimmed).length > 0) {
          matchingLines.push(trimmed.slice(0, 100));
        }
      }
      if (matchingLines.length > 0) {
        addFinding({
          id: "service.crontab_old_paseo",
          category: "service",
          severity: "warning",
          summary: `User crontab references an older Paseo command (${matchingLines.length} line${matchingLines.length === 1 ? "" : "s"})`,
          detail: `Matched crontab entries: ${matchingLines.slice(0, 3).join(" | ")}. Update them to invoke hexud.`,
          path: null,
          source: "crontab",
          fixable: false,
          action_id: null,
          manual_command: "crontab -e",
        });
      }
    }
  }

  // macOS launchd plists
  if (ctx.platform === "darwin") {
    const userAgentsDir = join(ctx.homeDir, "Library", "LaunchAgents");
    if (existsSync(userAgentsDir)) {
      for (const entry of safeReaddir(userAgentsDir).sort()) {
        if (!/paseo.*\.plist$/i.test(entry)) continue;
        const full = join(userAgentsDir, entry);
        const content = read(full);
        if (!content) continue;
        const programs = parseLaunchdProgramStrings(content);
        const usesHexu = programs[0] === xmlEscape(paseoLink) || programs[0] === xmlEscape(join(opt, "current", "hexud"));
        if (!usesHexu && programs.length > 0) {
          const rewrittenPreview = rewriteLaunchdPlist(content, paseoLink);
          const writable = isUserWritablePath(full, ctx);
          const canFix = writable && installedBinary !== undefined && rewrittenPreview !== null;
          const actionId = `service.update_launchd_${entry.replace(/[^a-z0-9]/gi, "_")}`;
          const backupPreview = nextBackupPath(full);
          addFinding(
            {
              id: "service.stale_launchd_agent",
              category: "service",
              severity: "blocker",
              summary: `macOS LaunchAgent ${entry} runs another Paseo installation`,
              detail: `${full} launches "${programs.slice(0, 2).join(" ")}" instead of ${paseoLink}.`,
              path: full,
              source: "launchd-user",
              fixable: canFix,
              action_id: canFix ? actionId : null,
              manual_command: canFix ? null : `update ProgramArguments in "${full}" to "${paseoLink}" and reload with launchctl`,
            },
            canFix
              ? {
                  id: actionId,
                  finding_id: "service.stale_launchd_agent",
                  kind: "update_launchd_agent",
                  summary: `Back up ${full} to ${backupPreview} and update ProgramArguments to ${paseoLink}`,
                  path: full,
                  backup_path: backupPreview,
                  interrupts_daemon: false,
                  reversible: true,
                  apply: () => {
                    const before = readFileSync(full, "utf8");
                    const updated = rewriteLaunchdPlist(before, paseoLink);
                    if (!updated) fail("io", `could not rewrite LaunchAgent ${full}`);
                    const backupPath = nextBackupPath(full);
                    replaceFile(backupPath, before, 0o600);
                    replaceFile(full, updated, 0o600);
                    return { backupPath, detail: "updated plist on disk. Reload the LaunchAgent when it is safe to interrupt work." };
                  },
                }
              : undefined,
          );
          addManual(`launchctl unload "${full}" && launchctl load "${full}"`);
        }
      }
    }

    for (const sysDir of ctx.systemPaths.launchdSystemDirs) {
      if (!existsSync(sysDir)) continue;
      for (const entry of safeReaddir(sysDir).sort()) {
        if (!/paseo.*\.plist$/i.test(entry)) continue;
        const full = join(sysDir, entry);
        addFinding({
          id: "service.launchd_system_plist",
          category: "service",
          severity: "warning",
          summary: `System launchd plist found: ${full}`,
          detail: "A system-wide launchd job may run an older Paseo daemon. hexu never modifies root-owned plists.",
          path: full,
          source: "launchd-system",
          fixable: false,
          action_id: null,
          manual_command: `sudo launchctl unload -w "${full}"`,
        });
      }
    }
  }

  // Windows Startup folder & Scheduled Tasks
  if (win) {
    const startupDir = ctx.env.APPDATA
      ? join(ctx.env.APPDATA, "Microsoft", "Windows", "Start Menu", "Programs", "Startup")
      : null;
    if (startupDir && existsSync(startupDir)) {
      for (const entry of safeReaddir(startupDir)) {
        if (/paseo/i.test(entry)) {
          const full = join(startupDir, entry);
          addFinding({
            id: "service.windows_startup",
            category: "service",
            severity: "warning",
            summary: `Windows Startup item references Paseo: ${entry}`,
            detail: `${full} may launch an older Paseo installation at login.`,
            path: full,
            source: "windows-startup",
            fixable: false,
            action_id: null,
            manual_command: `review or remove "${full}"`,
          });
        }
      }
    }
    if (ctx.probeSystemPackages) {
      const tasks = ctx.runCommand("schtasks", ["/Query", "/FO", "CSV", "/V"]);
      if (tasks.status === 0) {
        for (const line of tasks.stdout.split("\n")) {
          if (/paseo/i.test(line) && !line.toLowerCase().includes("hexud")) {
            const taskName = /^"[^"]*","([^"]+)"/.exec(line)?.[1] ?? "Paseo task";
            addFinding({
              id: "service.windows_scheduled_task",
              category: "service",
              severity: "warning",
              summary: `Windows Scheduled Task references Paseo: ${taskName}`,
              detail: "This scheduled task appears to invoke an older Paseo command instead of hexud.",
              path: taskName,
              source: "schtasks",
              fixable: false,
              action_id: null,
              manual_command: `schtasks /Change /TN "${taskName}" /DISABLE`,
            });
          }
        }
      }
    }
  }

  // -------------------------------------------------------------------------
  // 7. Home directory, config.json, external plugins (clang), mDNS, speech, env
  // -------------------------------------------------------------------------
  let parsedConfig: Record<string, unknown> | null = null;
  const configPath = join(ctx.paseoHome, "config.json");
  if (homeCfg.configError) {
    addFinding({
      id: "home.config_error",
      category: "home",
      severity: "blocker",
      summary: homeCfg.configError,
      detail: `${configPath} is not valid JSON; both Paseo and hexu fail to load invalid settings.`,
      path: configPath,
      source: "paseo-home",
      fixable: false,
      action_id: null,
      manual_command: `fix JSON syntax in "${configPath}"`,
    });
  } else if (existsSync(configPath)) {
    try {
      const raw = JSON.parse(readFileSync(configPath, "utf8").replace(/^\uFEFF/, ""));
      if (raw && typeof raw === "object" && !Array.isArray(raw)) {
        parsedConfig = raw as Record<string, unknown>;
      }
    } catch {
      // Handled above.
    }
  }

  const legacyDaemonJson = join(ctx.paseoHome, "daemon.json");
  if (existsSync(legacyDaemonJson)) {
    addFinding({
      id: "home.legacy_daemon_json",
      category: "home",
      severity: "warning",
      summary: `Unexpected daemon.json found in ${ctx.paseoHome}`,
      detail: "Paseo reads settings from config.json, not daemon.json. Settings in daemon.json are ignored.",
      path: legacyDaemonJson,
      source: "paseo-home",
      fixable: false,
      action_id: null,
      manual_command: `merge any needed settings from "${legacyDaemonJson}" into "${configPath}"`,
    });
  }

  if (parsedConfig) {
    const daemonObj = parsedConfig.daemon as Record<string, unknown> | undefined;
    if (daemonObj && typeof daemonObj === "object" && daemonObj.serviceProxy !== undefined) {
      addFinding({
        id: "home.deprecated_service_proxy",
        category: "home",
        severity: "info",
        summary: "Deprecated daemon.serviceProxy key present in config.json",
        detail: "Paseo ignores daemon.serviceProxy.",
        path: configPath,
        source: "paseo-home",
        fixable: false,
        action_id: null,
        manual_command: null,
      });
    }
  }

  if (existsSync(ctx.paseoHome)) {
    if (!win) {
      const homeInfo = safeStat(ctx.paseoHome);
      if (homeInfo && (homeInfo.mode & 0o077) !== 0) {
        const writable = isUserWritablePath(ctx.paseoHome, ctx);
        const actionId = "home.fix_permissions";
        addFinding(
          {
            id: "home.loose_permissions",
            category: "home",
            severity: "warning",
            summary: `${ctx.paseoHome} is readable/writable by group or others (mode 0${(homeInfo.mode & 0o777).toString(8)})`,
            detail: "Paseo stores credentials, tokens, and session history under PASEO_HOME and expects mode 0700.",
            path: ctx.paseoHome,
            source: "paseo-home",
            fixable: writable,
            action_id: writable ? actionId : null,
            manual_command: writable ? null : `chmod 700 "${ctx.paseoHome}"`,
          },
          writable
            ? {
                id: actionId,
                finding_id: "home.loose_permissions",
                kind: "chmod_home",
                summary: `Set ${ctx.paseoHome} permissions to 0700`,
                path: ctx.paseoHome,
                backup_path: null,
                interrupts_daemon: false,
                reversible: true,
                apply: () => {
                  chmodSync(ctx.paseoHome, 0o700);
                  return { backupPath: null, detail: "changed directory mode to 0700" };
                },
              }
            : undefined,
        );
      }
    }
    // Check PASEO_HOME ownership & writability (including SQLite files)
    if (!win && ctx.uid !== undefined && ctx.uid !== 0) {
      const checkPaths = [
        ctx.paseoHome,
        configPath,
        join(ctx.paseoHome, "daemon.db"),
        join(ctx.paseoHome, "daemon.db-wal"),
        join(ctx.paseoHome, "daemon.db-shm"),
      ];
      const badOwnership: string[] = [];
      const badWritable: string[] = [];
      for (const p of checkPaths) {
        const info = safeStat(p);
        if (!info) continue;
        if (info.uid !== ctx.uid) {
          badOwnership.push(`${p} (uid ${info.uid})`);
        } else if ((info.mode & 0o200) === 0) {
          badWritable.push(`${p} (mode 0${(info.mode & 0o777).toString(8)})`);
        }
      }
      if (badOwnership.length > 0 || badWritable.length > 0) {
        const problems = [...badOwnership, ...badWritable];
        addFinding({
          id: "home.ownership_or_permissions",
          category: "home",
          severity: "blocker",
          summary: `PASEO_HOME has root-owned or unwritable path(s): ${problems.slice(0, 3).join(", ")}`,
          detail: `Running Paseo under sudo or with restrictive permissions leaves files that the user daemon cannot update: ${problems.join(", ")}.`,
          path: ctx.paseoHome,
          source: "paseo-home",
          fixable: false,
          action_id: null,
          manual_command:
            badOwnership.length > 0
              ? `sudo chown -R "$(id -un):$(id -gn)" "${ctx.paseoHome}"`
              : `chmod -R u+rwX "${ctx.paseoHome}"`,
        });
      }
    }

    const hasExistingData = HOME_DATA_MARKERS.some((marker) => existsSync(join(ctx.paseoHome, marker)));
    if (hasExistingData) {
      addFinding({
        id: "home.shared_data",
        category: "home",
        severity: "info",
        summary: `Existing Paseo data detected in ${ctx.paseoHome}`,
        detail: "hexu shares this home directory in place and keeps existing projects, agents, and workspaces.",
        path: ctx.paseoHome,
        source: "paseo-home",
        fixable: false,
        action_id: null,
        manual_command: null,
      });
    }
  }

  // Configured worktrees.root existence and writability check
  if (parsedConfig) {
    const wtObj = parsedConfig.worktrees as Record<string, unknown> | undefined;
    if (wtObj && typeof wtObj === "object" && typeof wtObj.root === "string" && wtObj.root.trim().length > 0) {
      const wtRoot = resolve(ctx.paseoHome, wtObj.root.trim());
      if (!existsSync(wtRoot)) {
        addFinding({
          id: "home.worktrees_root_missing",
          category: "home",
          severity: "warning",
          summary: `Configured worktrees.root does not exist: ${wtRoot}`,
          detail: "Managed Git worktree creation will fail until this directory exists and is writable.",
          path: wtRoot,
          source: "paseo-home",
          fixable: false,
          action_id: null,
          manual_command: `mkdir -p "${wtRoot}"`,
        });
      } else if (!win && ctx.uid !== undefined && ctx.uid !== 0) {
        const wtInfo = safeStat(wtRoot);
        if (wtInfo && (wtInfo.uid !== ctx.uid || (wtInfo.mode & 0o200) === 0)) {
          const wrongOwner = wtInfo.uid !== ctx.uid;
          addFinding({
            id: "home.worktrees_root_unwritable",
            category: "home",
            severity: "warning",
            summary: `Configured worktrees.root is not writable: ${wtRoot}`,
            detail: wrongOwner
              ? `${wtRoot} is owned by uid ${wtInfo.uid} instead of uid ${ctx.uid}.`
              : `${wtRoot} has mode 0${(wtInfo.mode & 0o777).toString(8)} and is not writable by its owner.`,
            path: wtRoot,
            source: "paseo-home",
            fixable: false,
            action_id: null,
            manual_command: wrongOwner
              ? `sudo chown -R "$(id -un):$(id -gn)" "${wtRoot}"`
              : `chmod u+rwx "${wtRoot}"`,
          });
        }
      }
    }
  }

  // Side-by-side legacy ~/.paseo-bun home directory
  const paseoBunHome = join(ctx.homeDir, ".paseo-bun");
  if (existsSync(paseoBunHome) && !samePath(ctx.paseoHome, paseoBunHome, win)) {
    addFinding({
      id: "home.legacy_paseo_bun_home",
      category: "home",
      severity: "info",
      summary: `Separate Paseo Bun home directory exists: ${paseoBunHome}`,
      detail: `hexu uses ${ctx.paseoHome} by default; projects, agents, and settings stored under ${paseoBunHome} are separate.`,
      path: paseoBunHome,
      source: "paseo-bun",
      fixable: false,
      action_id: null,
      manual_command: null,
    });
  }

  // Bundled plugins left unseeded on an unmigrated existing Paseo home
  if (activeRelease) {
    const releaseDir = join(opt, activeRelease);
    if (hasBundledPlugins(releaseDir) && isUnmigratedExistingPaseoHome(ctx.paseoHome)) {
      const tag = readTagFile(join(releaseDir, ".hexu-tag")) ?? activeRelease;
      const pluginsDir = join(ctx.paseoHome, "plugins");
      const writable = isUserWritablePath(ctx.paseoHome, ctx);
      const actionId = "plugins.sync_bundled";
      addFinding({
        id: "plugins.bundled_unseeded",
        category: "plugins",
        severity: "info",
        summary: `hexu bundled plugins have not been seeded into ${pluginsDir} yet`,
        detail: "hexu install leaves existing Paseo homes untouched until migration. Syncing copies bundled plugins into <home>/plugins and registers new ones in config.json without overwriting user-installed plugins.",
        path: pluginsDir,
        source: "plugins",
        fixable: writable,
        action_id: writable ? actionId : null,
        manual_command: writable ? null : "hexu plugins sync",
      });
      if (writable) {
        actions.push({
          id: actionId,
          finding_id: "plugins.bundled_unseeded",
          kind: "sync_bundled_plugins",
          summary: `Seed hexu bundled plugins into ${pluginsDir}`,
          path: pluginsDir,
          backup_path: null,
          interrupts_daemon: false,
          reversible: true,
          apply: () => {
            const sync = syncBundledPlugins({
              releaseDir,
              paseoHome: ctx.paseoHome,
              tag,
              hasSortieBinary: () => detectSortieBinary(ctx.env, ctx.homeDir, ctx.platform),
            });
            const parts: string[] = [];
            if (sync.seeded.length > 0) parts.push(`seeded ${sync.seeded.join(", ")}`);
            if (sync.updated.length > 0) parts.push(`updated ${sync.updated.join(", ")}`);
            if (sync.skippedUser.length > 0) parts.push(`preserved user-installed ${sync.skippedUser.join(", ")}`);
            return {
              backupPath: null,
              detail: parts.length > 0 ? parts.join("; ") : "bundled plugins up to date",
            };
          },
        });
      }
    }
  }

  // External plugins needing clang on native daemon
  const serverPlugins = collectPluginServerEntries(ctx.paseoHome, parsedConfig);
  if (serverPlugins.length > 0) {
    const clangPath = findOnPath("clang", ctx);
    const names = serverPlugins.map((p) => p.id).join(", ");
    const hasRequired = serverPlugins.some((p) => p.required);
    if (!clangPath) {
      addFinding({
        id: "plugins.missing_clang",
        category: "plugins",
        severity: hasRequired ? "blocker" : "warning",
        summary: `External server plugin(s) (${names}) need clang on PATH`,
        detail: "The native hexu daemon compiles external plugin server code with Porffor and clang; without clang those plugins will fail to start.",
        path: serverPlugins[0].dir,
        source: "plugins",
        fixable: false,
        action_id: null,
        manual_command: installClangHint(ctx),
      });
    } else {
      addFinding({
        id: "plugins.server_compile_note",
        category: "plugins",
        severity: "info",
        summary: `${serverPlugins.length} external server plugin(s) found (${names}); clang is available at ${clangPath}`,
        detail: `First startup compiles external server plugins into ${join(ctx.paseoHome, "native-plugins")} (about 1 minute once, then cached).`,
        path: serverPlugins[0].dir,
        source: "plugins",
        fixable: false,
        action_id: null,
        manual_command: null,
      });
    }
  }

  // .local mDNS / Avahi hostname caveat on static Linux builds
  if (ctx.platform === "linux") {
    const localHosts = findDotLocalHostnames(parsedConfig, ctx.env);
    if (localHosts.length > 0) {
      addFinding({
        id: "environment.mdns_local_hostname",
        category: "environment",
        severity: "warning",
        summary: `.local hostname(s) configured: ${localHosts.join(", ")}`,
        detail: "Static Linux hexud binaries resolve only /etc/hosts and DNS; Avahi/mDNS .local names do not resolve in them.",
        path: configPath,
        source: "config",
        fixable: false,
        action_id: null,
        manual_command: `replace ${localHosts.join(", ")} with an IP/DNS name or add an entry to /etc/hosts`,
      });
    }
  }

  // transcribe.cpp speech worker library check
  if (activeRelease && existsSync(join(opt, activeRelease, "transcribe.json")) && !existsSync(join(opt, activeRelease, "transcribe"))) {
    addFinding({
      id: "environment.transcribe_missing",
      category: "environment",
      severity: "warning",
      summary: "transcribe.cpp library is missing from the active release",
      detail: "Local GGUF speech/dictation models require the precompiled transcribe.cpp library.",
      path: join(opt, activeRelease, "transcribe"),
      source: "speech",
      fixable: false,
      action_id: null,
      manual_command: "hexu install",
    });
  }

  // Environment variable caveats
  if (ctx.env.PASEO_DESKTOP_MANAGED === "1") {
    addFinding({
      id: "environment.desktop_managed_env",
      category: "environment",
      severity: "warning",
      summary: "PASEO_DESKTOP_MANAGED=1 is set in the current environment",
      detail: "Starting a daemon with PASEO_DESKTOP_MANAGED=1 marks it as desktop-managed and blocks normal hexu management.",
      path: null,
      source: "env",
      fixable: false,
      action_id: null,
      manual_command: "unset PASEO_DESKTOP_MANAGED",
    });
  }

  // Runtime prerequisites: git on PATH
  if (!findOnPath("git", ctx)) {
    addFinding({
      id: "environment.missing_git",
      category: "environment",
      severity: "blocker",
      summary: "git is not on PATH",
      detail: "Paseo requires git for project repositories, diffs, and managed worktrees.",
      path: null,
      source: "env",
      fixable: false,
      action_id: null,
      manual_command: installGitHint(ctx),
    });
  }

  // Linux cgroup v2, sandbox tools (bwrap, socat), and glibc >= 2.28 for hexu-ui
  if (ctx.platform === "linux") {
    const cgroupV2 = existsSync(join(ctx.systemPaths.cgroupRoot, "cgroup.controllers"));
    const cgroupWritable = cgroupV2 && isUserWritablePath(ctx.systemPaths.cgroupRoot, ctx);
    const hasSystemdCgroup = cgroupV2 && existsSync(ctx.systemPaths.systemdRuntime);
    if (!hasSystemdCgroup && !cgroupWritable) {
      addFinding({
        id: "environment.cgroup_v2_unavailable",
        category: "environment",
        severity: "info",
        summary: "Linux cgroup v2 daemon limits are unavailable",
        detail: "Without systemd user scopes or a writable cgroup v2 hierarchy, hexu start degrades to per-process ulimit instead of aggregate memory/CPU limits.",
        path: ctx.systemPaths.cgroupRoot,
        source: "cgroup",
        fixable: false,
        action_id: null,
        manual_command: null,
      });
    }

    const missingSandboxTools: string[] = [];
    if (!findOnPath("bwrap", ctx)) missingSandboxTools.push("bwrap");
    if (!findOnPath("socat", ctx)) missingSandboxTools.push("socat");
    if (missingSandboxTools.length > 0) {
      addFinding({
        id: "environment.missing_sandbox_tools",
        category: "environment",
        severity: "info",
        summary: `Optional Linux sandbox tool(s) not on PATH: ${missingSandboxTools.join(", ")}`,
        detail: "Claude Code sandboxing, Bug Reports sandboxing, and hexu mount options require bubblewrap (bwrap) and socat.",
        path: null,
        source: "env",
        fixable: false,
        action_id: null,
        manual_command: null,
      });
    }

    if (ctx.probeSystemPackages && (existsSync(join(opt, "current", "hexu-ui")) || existsSync(uiLink))) {
      let glibc = parseGlibcVersion(ctx.runCommand("ldd", ["--version"]).stdout);
      if (!glibc) {
        glibc = parseGlibcVersion(ctx.runCommand("getconf", ["GNU_LIBC_VERSION"]).stdout);
      }
      if (glibc && (glibc.major < 2 || (glibc.major === 2 && glibc.minor < 28))) {
        addFinding({
          id: "environment.glibc_too_old",
          category: "environment",
          severity: "blocker",
          summary: `System glibc ${glibc.major}.${glibc.minor} is older than 2.28 required by hexu-ui`,
          detail: "hexu-ui requires glibc 2.28 or newer on Linux. The static hexu and hexud binaries do not require glibc.",
          path: existsSync(uiLink) ? uiLink : join(opt, "current", "hexu-ui"),
          source: "glibc",
          fixable: false,
          action_id: null,
          manual_command: null,
        });
      }
    }
  }

  // Hardcoded old Paseo paths in agent/editor MCP configs (read-only!)
  const agentConfigPaths = [
    join(ctx.homeDir, ".claude.json"),
    join(ctx.homeDir, ".codex", "config.toml"),
    join(ctx.xdgConfigHome, "opencode", "opencode.json"),
    join(ctx.homeDir, ".cursor", "mcp.json"),
  ];
  for (const cfgPath of agentConfigPaths) {
    const info = safeStat(cfgPath);
    if (!info || !info.isFile() || info.size > 524_288) continue;
    const text = read(cfgPath);
    if (!text) continue;
    const hits = findOldPaseoReferencesInText(text);
    if (hits.length > 0) {
      addFinding({
        id: "environment.agent_config_old_paseo",
        category: "environment",
        severity: "warning",
        summary: `Agent/editor config references an older Paseo path: ${cfgPath}`,
        detail: `Found ${hits.slice(0, 3).join(", ")}. Update it to point at hexud (hexu migrate never edits agent/editor configs).`,
        path: cfgPath,
        source: "agent-config",
        fixable: false,
        action_id: null,
        manual_command: `review and update Paseo path in "${cfgPath}"`,
      });
    }
  }

  // -------------------------------------------------------------------------
  // 8. Stale standalone unpack directories & $OPT leftovers
  // -------------------------------------------------------------------------
  const unpackRoot = standaloneUnpackRoot(ctx);
  if (existsSync(unpackRoot)) {
    const entries = safeReaddir(unpackRoot).filter((name) => {
      const full = join(unpackRoot, name);
      return safeLstat(full)?.isDirectory() === true;
    });
    if (entries.length > 0) {
      const procUsage = collectUsedPathsFromProc(ctx);
      for (const entry of entries.sort()) {
        const dir = join(unpackRoot, entry);
        const dirReal = safeRealpath(dir) ?? dir;
        const inUse = procUsage.executables.some((exePath) => isUnder(dir, exePath) || isUnder(dirReal, exePath));
        if (inUse) {
          addFinding({
            id: "cleanup.standalone_unpack_in_use",
            category: "cleanup",
            severity: "warning",
            summary: `Standalone hexud unpack directory is still in use: ${dir}`,
            detail: "A running process is executing from this standalone unpack folder instead of the hexu-managed release.",
            path: dir,
            source: "standalone-unpack",
            fixable: false,
            action_id: null,
            manual_command: `stop the standalone daemon, then remove "${dir}"`,
          });
        } else {
          const canClean = procUsage.verified && isUserWritablePath(dir, ctx);
          const actionId = `cleanup.unpack_${entry.replace(/[^a-z0-9]/gi, "_")}`;
          addFinding(
            {
              id: "cleanup.stale_standalone_unpack",
              category: "cleanup",
              severity: "info",
              summary: `Unused standalone hexud unpack directory: ${dir}`,
              detail: "Left behind from running a downloaded hexud binary directly without hexu.",
              path: dir,
              source: "standalone-unpack",
              fixable: canClean,
              action_id: canClean ? actionId : null,
              manual_command: canClean ? null : `rm -rf "${dir}"`,
            },
            canClean
              ? {
                  id: actionId,
                  finding_id: "cleanup.stale_standalone_unpack",
                  kind: "clean_unpack_dir",
                  summary: `Remove unused standalone unpack directory ${dir}`,
                  path: dir,
                  backup_path: null,
                  interrupts_daemon: false,
                  reversible: false,
                  apply: () => {
                    rmSync(dir, { recursive: true, force: true });
                    return { backupPath: null, detail: "removed unused standalone unpack directory" };
                  },
                }
              : undefined,
          );
        }
      }
    }
  }

  // Leftover .stage or transcribe.partial inside $OPT
  const stageDir = join(opt, ".stage");
  const lockFile = join(ctx.prefix, "opt", ".hexu.lock");
  if (existsSync(stageDir) && !existsSync(lockFile)) {
    const writable = isUserWritablePath(stageDir, ctx);
    const actionId = "cleanup.opt_stage";
    addFinding(
      {
        id: "cleanup.opt_stage",
        category: "cleanup",
        severity: "warning",
        summary: `Leftover partial install staging directory: ${stageDir}`,
        detail: "An interrupted hexu install/update left a .stage directory behind.",
        path: stageDir,
        source: "hexu",
        fixable: writable,
        action_id: writable ? actionId : null,
        manual_command: writable ? null : `rm -rf "${stageDir}"`,
      },
      writable
        ? {
            id: actionId,
            finding_id: "cleanup.opt_stage",
            kind: "clean_stage",
            summary: `Remove leftover staging directory ${stageDir}`,
            path: stageDir,
            backup_path: null,
            interrupts_daemon: false,
            reversible: false,
            apply: () => {
              rmSync(stageDir, { recursive: true, force: true });
              return { backupPath: null, detail: "removed leftover .stage directory" };
            },
          }
        : undefined,
    );
  }

  if (existsSync(opt)) {
    let retainedCount = 0;
    for (const entry of safeReaddir(opt)) {
      if (entry.startsWith(".") || entry === "current") continue;
      const full = join(opt, entry);
      const info = safeLstat(full);
      if (!info?.isDirectory()) continue;
      if (releaseBinaryIn(full, ctx)) retainedCount++;
      const partialTranscribe = join(full, "transcribe.partial");
      if (existsSync(partialTranscribe) && !existsSync(lockFile)) {
        const writable = isUserWritablePath(partialTranscribe, ctx);
        const actionId = `cleanup.partial_transcribe_${entry.replace(/[^a-z0-9]/gi, "_")}`;
        addFinding(
          {
            id: "cleanup.transcribe_partial",
            category: "cleanup",
            severity: "warning",
            summary: `Leftover partial transcribe.cpp directory: ${partialTranscribe}`,
            detail: "An interrupted transcribe.cpp extraction left a partial folder behind.",
            path: partialTranscribe,
            source: "hexu",
            fixable: writable,
            action_id: writable ? actionId : null,
            manual_command: writable ? null : `rm -rf "${partialTranscribe}"`,
          },
          writable
            ? {
                id: actionId,
                finding_id: "cleanup.transcribe_partial",
                kind: "clean_stage",
                summary: `Remove leftover ${partialTranscribe}`,
                path: partialTranscribe,
                backup_path: null,
                interrupts_daemon: false,
                reversible: false,
                apply: () => {
                  rmSync(partialTranscribe, { recursive: true, force: true });
                  return { backupPath: null, detail: "removed transcribe.partial" };
                },
              }
            : undefined,
        );
      }
    }
    if (retainedCount > 2) {
      addFinding({
        id: "cleanup.unpruned_releases",
        category: "cleanup",
        severity: "info",
        summary: `${retainedCount} retained releases in ${opt}`,
        detail: "Older unused releases beyond active and rollback can be reclaimed.",
        path: opt,
        source: "hexu",
        fixable: false,
        action_id: null,
        manual_command: "hexu prune --dry-run",
      });
    }
  }

  // Sort findings by severity (blocker -> warning -> info), preserving discovery order within severity
  const rank: Record<Severity, number> = { blocker: 0, warning: 1, info: 2 };
  findings.sort((a, b) => rank[a.severity] - rank[b.severity]);

  return { pathEntries, findings, actions, manualSteps };
}

function toPublicAction(action: InternalAction): MigrationAction {
  return {
    id: action.id,
    finding_id: action.finding_id,
    kind: action.kind,
    summary: action.summary,
    path: action.path,
    backup_path: action.backup_path,
    interrupts_daemon: action.interrupts_daemon,
    reversible: action.reversible,
  };
}

export function formatMigrateText(report: MigrateReport): string {
  const lines: string[] = [];
  lines.push(`prefix: ${report.prefix}`);
  lines.push(`home: ${report.home}`);
  const summaryParts = [
    `${report.counts.blockers} blocker${report.counts.blockers === 1 ? "" : "s"}`,
    `${report.counts.warnings} warning${report.counts.warnings === 1 ? "" : "s"}`,
    `${report.counts.info} info`,
    `${report.counts.fixable} fixable`,
  ];
  lines.push(`summary: ${summaryParts.join(", ")}`);

  if (report.path_entries.length > 0) {
    lines.push("");
    lines.push("PATH commands (in lookup order):");
    for (const entry of report.path_entries) {
      const tag = entry.shadows_hexu ? " [SHADOWS hexu]" : "";
      const target = entry.target && entry.target !== entry.path ? ` -> ${entry.target}` : "";
      lines.push(`  [${entry.dir_index + 1}] ${entry.name}: ${entry.path}${target} (${entry.kind})${tag}`);
    }
  }

  if (report.findings.length === 0) {
    lines.push("");
    lines.push("No migration issues found.");
  } else {
    lines.push("");
    lines.push("Findings:");
    for (const f of report.findings) {
      const badge = f.severity.toUpperCase().padEnd(7);
      const fixTag = f.fixable ? " [fixable]" : "";
      lines.push(`  ${badge} [${f.category}] ${f.summary}${fixTag}`);
      lines.push(`          ${f.detail}`);
      if (f.id === "daemon.foreign_running" && f.source === "Node.js Paseo") {
        lines.push(`Warning: ${STANDARD_PASEO_NOTICE}`);
      }
      if (f.path) lines.push(`          path: ${f.path}`);
      if (f.manual_command) lines.push(`          manual: ${f.manual_command}`);
    }
  }

  if (report.applied.length > 0) {
    lines.push("");
    lines.push("Applied fixes:");
    for (const item of report.applied) {
      const detail = item.detail ? ` (${item.detail})` : "";
      lines.push(`  FIXED   ${item.summary}${detail}`);
    }
  }

  if (report.skipped.length > 0) {
    lines.push("");
    lines.push("Planned / skipped fixes:");
    for (const item of report.skipped) {
      const detail = item.detail ? ` — ${item.detail}` : "";
      lines.push(`  SKIPPED ${item.summary}${detail}`);
    }
  }

  if (report.manual_steps.length > 0) {
    lines.push("");
    lines.push("Manual steps:");
    for (const step of report.manual_steps) {
      lines.push(`  - ${step}`);
    }
  }

  return lines.join("\n");
}

/** Runs migration inspection and optional safe fixes. Pure against `ctx` for deterministic testing. */
export async function runMigrate(ctx: MigrateContext, options: MigrateOptions): Promise<MigrateReport> {
  const { pathEntries, findings, actions, manualSteps } = inspectAndPlan(ctx, options);
  const applied: MigrationOutcome[] = [];
  const skipped: MigrationOutcome[] = [];
  const effectiveManual = [...manualSteps];
  const addManual = (cmd: string) => {
    if (!effectiveManual.includes(cmd)) effectiveManual.push(cmd);
  };

  let shouldApplySafe = false;
  let shouldApplyDaemon = false;
  let previewPrinted = false;

  if (options.dryRun) {
    for (const action of actions) {
      skipped.push({
        id: action.id,
        summary: action.summary,
        path: action.path,
        backup_path: action.backup_path,
        detail: "dry-run",
      });
    }
  } else if (actions.length > 0) {
    const safeActions = actions.filter((a) => !a.interrupts_daemon);
    const daemonActions = actions.filter((a) => a.interrupts_daemon);

    if (options.fix) {
      if (options.yes || !ctx.isInteractive) {
        shouldApplySafe = true;
        // Daemon-interrupting actions require explicit --yes in non-interactive mode.
        shouldApplyDaemon = options.includeDaemon && options.yes;
      } else {
        // Interactive TTY with --fix (no --yes): show plan and confirm
        note("\nPlanned safe fixes:");
        for (const a of safeActions) note(`  - ${a.summary}`);
        if (safeActions.length > 0) {
          shouldApplySafe = await ctx.promptConfirmFn(`Apply ${safeActions.length} safe fix${safeActions.length === 1 ? "" : "es"}? [y/N] `);
        }
        if (options.includeDaemon && daemonActions.length > 0) {
          note("\nDaemon-interrupting actions:");
          for (const a of daemonActions) note(`  - ${a.summary}`);
          shouldApplyDaemon = await ctx.promptConfirmFn(
            "Warning: this interrupts running agents and active turns. Proceed? [y/N] ",
          );
        }
      }
    } else if (ctx.isInteractive) {
      // Interactive inspect mode: show findings once, then offer to apply safe fixes.
      const previewReport: MigrateReport = {
        prefix: ctx.prefix,
        home: ctx.paseoHome,
        dry_run: false,
        fix_requested: false,
        include_daemon: options.includeDaemon,
        install_service: Boolean(options.installService),
        changed: false,
        counts: countFindings(findings),
        path_entries: pathEntries,
        findings,
        actions: actions.map(toPublicAction),
        applied: [],
        skipped: [],
        manual_steps: effectiveManual,
      };
      console.log(formatMigrateText(previewReport));
      previewPrinted = true;
      if (safeActions.length > 0) {
        note("\nAvailable automatic fixes (safe and reversible):");
        for (const a of safeActions) note(`  - ${a.summary}`);
        shouldApplySafe = await ctx.promptConfirmFn(
          `Apply ${safeActions.length} safe fix${safeActions.length === 1 ? "" : "es"} now? [y/N] `,
        );
      }
      if (options.includeDaemon && daemonActions.length > 0) {
        note("\nDaemon-interrupting actions:");
        for (const a of daemonActions) note(`  - ${a.summary}`);
        shouldApplyDaemon = await ctx.promptConfirmFn(
          "Warning: this interrupts running agents and active turns. Proceed? [y/N] ",
        );
      }
    }

    const applyAll = () => {
      for (const action of actions) {
        const allowed = action.interrupts_daemon ? shouldApplyDaemon : shouldApplySafe;
        if (!allowed) {
          const reason = action.interrupts_daemon
            ? options.fix && !options.yes && !ctx.isInteractive
              ? "requires --yes in non-interactive mode (interrupts active agents)"
              : "declined or --include-daemon not confirmed"
            : options.fix
              ? "declined by user"
              : "inspect only (re-run with --fix to apply)";
          skipped.push({
            id: action.id,
            summary: action.summary,
            path: action.path,
            backup_path: action.backup_path,
            detail: reason,
          });
          if (action.interrupts_daemon) {
            const finding = findings.find((f) => f.id === action.finding_id);
            if (finding?.manual_command) addManual(finding.manual_command);
          }
          continue;
        }

        try {
          const outcome = action.apply();
          applied.push({
            id: action.id,
            summary: action.summary,
            path: action.path,
            backup_path: outcome.backupPath,
            detail: outcome.detail,
          });
        } catch (error) {
          const message = error instanceof Error ? error.message : String(error);
          warn(`fix "${action.id}" failed: ${message}`);
          skipped.push({
            id: action.id,
            summary: action.summary,
            path: action.path,
            backup_path: action.backup_path,
            detail: `failed: ${message}`,
          });
        }
      }
    };

    const anyAllowed = actions.some((a) => (a.interrupts_daemon ? shouldApplyDaemon : shouldApplySafe));
    if (anyAllowed && ctx.withLock) ctx.withLock(applyAll);
    else applyAll();
  }

  const finalReport: MigrateReport = {
    prefix: ctx.prefix,
    home: ctx.paseoHome,
    dry_run: options.dryRun,
    fix_requested: options.fix,
    include_daemon: options.includeDaemon,
    install_service: Boolean(options.installService),
    changed: applied.length > 0,
    counts: countFindings(findings),
    path_entries: pathEntries,
    findings,
    actions: actions.map(toPublicAction),
    applied,
    skipped,
    manual_steps: effectiveManual,
  };
  if (previewPrinted) {
    (finalReport as MigrateReport & { _previewPrinted?: boolean })._previewPrinted = true;
  }
  return finalReport;
}

function countFindings(findings: MigrationFinding[]) {
  let blockers = 0;
  let warnings = 0;
  let info = 0;
  let fixable = 0;
  for (const f of findings) {
    if (f.severity === "blocker") blockers++;
    else if (f.severity === "warning") warnings++;
    else info++;
    if (f.fixable) fixable++;
  }
  return { blockers, warnings, info, fixable };
}

export function emitMigrateReport(report: MigrateReport): void {
  const previewed = (report as MigrateReport & { _previewPrinted?: boolean })._previewPrinted === true;
  if (previewed) {
    delete (report as MigrateReport & { _previewPrinted?: boolean })._previewPrinted;
    const lines: string[] = [];
    if (report.applied.length > 0) {
      lines.push("");
      lines.push("Applied fixes:");
      for (const item of report.applied) {
        const detail = item.detail ? ` (${item.detail})` : "";
        lines.push(`  FIXED   ${item.summary}${detail}`);
      }
    } else {
      lines.push("");
      lines.push("No changes made. Re-run with: hexu migrate --fix");
    }
    if (report.skipped.length > 0 && report.applied.length > 0) {
      lines.push("");
      lines.push("Skipped fixes:");
      for (const item of report.skipped) {
        const detail = item.detail ? ` — ${item.detail}` : "";
        lines.push(`  SKIPPED ${item.summary}${detail}`);
      }
    }
    console.log(lines.join("\n"));
    return;
  }
  result(report, formatMigrateText(report));
}
