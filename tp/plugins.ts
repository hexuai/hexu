// Seeds and refreshes TurboPaseo's bundled Paseo plugins in PASEO_HOME/plugins.
// Kept compatible with Porffor's native Node subset.
import { createHash } from "node:crypto";
import {
  chmodSync,
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { acquireLockFile, flushDir, flushFile, flushTree } from "./files.ts";

export const BUNDLED_MARKER = ".turbopaseo-bundled";
export const SEEDED_STATE_FILE = ".turbopaseo-seeded.json";
export const LEGACY_BUNDLED_STATE_FILE = ".turbopaseo-bundled-plugins.json";

const EXISTING_PASEO_HOME_MARKERS = [
  "config.json",
  "paseo.db",
  "daemon.sqlite",
  "daemon.pid",
  "paseo.pid",
  "daemon.sock",
  "paseo.sock",
];

function pathExists(filePath: string): boolean {
  try {
    lstatSync(filePath);
    return true;
  } catch {
    return false;
  }
}

/**
 * Returns true when `paseoHome` already has TurboPaseo bundled-plugin tracking
 * state or any plugin directory marked with `.turbopaseo-bundled`.
 */
export function hasTurboPaseoPluginState(paseoHome: string): boolean {
  const home = resolve(paseoHome);
  const pluginsDir = join(home, "plugins");
  if (
    existsSync(join(pluginsDir, SEEDED_STATE_FILE)) ||
    existsSync(join(home, SEEDED_STATE_FILE)) ||
    existsSync(join(pluginsDir, LEGACY_BUNDLED_STATE_FILE)) ||
    existsSync(join(home, LEGACY_BUNDLED_STATE_FILE))
  ) {
    return true;
  }
  if (!existsSync(pluginsDir)) return false;
  let entries: string[];
  try {
    entries = readdirSync(pluginsDir);
  } catch {
    return false;
  }
  for (const name of entries) {
    if (name.startsWith(".")) continue;
    const entryDir = join(pluginsDir, name);
    try {
      if (lstatSync(entryDir).isDirectory() && existsSync(join(entryDir, BUNDLED_MARKER))) {
        return true;
      }
    } catch {
      // Ignore disappearing or unreadable entries.
    }
  }
  return false;
}

/**
 * Returns true when `paseoHome` already has regular Paseo data (`config.json`,
 * `paseo.db`, `daemon.sqlite`, `daemon.pid`, `paseo.pid`, `daemon.sock`, or
 * `paseo.sock`) and does not yet carry TurboPaseo bundled-plugin markers.
 */
export function isUnmigratedExistingPaseoHome(paseoHome: string): boolean {
  const home = resolve(paseoHome);
  if (!existsSync(home)) return false;
  if (hasTurboPaseoPluginState(home)) return false;
  for (const name of EXISTING_PASEO_HOME_MARKERS) {
    if (pathExists(join(home, name))) return true;
  }
  return false;
}

/** Returns true when `releaseDir` contains at least one bundled plugin. */
export function hasBundledPlugins(releaseDir: string): boolean {
  return discoverBundledPlugins(releaseDir).length > 0;
}

const PLUGIN_ID_RE = /^[a-z][a-z0-9-]*$/;
const IS_WIN = process.platform === "win32";

export interface SyncBundledPluginsOptions {
  releaseDir: string;
  paseoHome: string;
  tag: string;
  /** Override detection of whether the `sortie` CLI binary is installed. */
  hasSortieBinary?: () => boolean;
  /** Override detection of whether an eligible Daybreak hardware-key session is present. */
  hasDaybreakSession?: () => boolean;
}

const BASE64URL_ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const JWT_SEGMENT_RE = /^[\w-]+$/;

function isAbsolutePath(pathStr: string): boolean {
  return pathStr.startsWith("/") || /^[A-Za-z]:[\\/]/.test(pathStr) || pathStr.startsWith("\\\\");
}

function decodeBase64UrlToUtf8(input: string): string | null {
  if (input.length === 0) return null;
  const bytes: number[] = [];
  let buf = 0;
  let bits = 0;
  for (let i = 0; i < input.length; i++) {
    const ch = input[i]!;
    if (ch === "=") break;
    const idx = BASE64URL_ALPHABET.indexOf(ch);
    if (idx < 0) return null;
    buf = (buf << 6) | idx;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      bytes.push((buf >> bits) & 0xff);
    }
  }
  let out = "";
  let i = 0;
  while (i < bytes.length) {
    const b0 = bytes[i++]!;
    if (b0 < 0x80) {
      out += String.fromCharCode(b0);
    } else if ((b0 & 0xe0) === 0xc0 && i < bytes.length) {
      const b1 = bytes[i++]!;
      if ((b1 & 0xc0) !== 0x80) return null;
      const cp = ((b0 & 0x1f) << 6) | (b1 & 0x3f);
      if (cp < 0x80) return null;
      out += String.fromCharCode(cp);
    } else if ((b0 & 0xf0) === 0xe0 && i + 1 < bytes.length) {
      const b1 = bytes[i++]!;
      const b2 = bytes[i++]!;
      if ((b1 & 0xc0) !== 0x80 || (b2 & 0xc0) !== 0x80) return null;
      const cp = ((b0 & 0x0f) << 12) | ((b1 & 0x3f) << 6) | (b2 & 0x3f);
      if (cp < 0x800 || (cp >= 0xd800 && cp <= 0xdfff)) return null;
      out += String.fromCharCode(cp);
    } else if ((b0 & 0xf8) === 0xf0 && i + 2 < bytes.length) {
      const b1 = bytes[i++]!;
      const b2 = bytes[i++]!;
      const b3 = bytes[i++]!;
      if ((b1 & 0xc0) !== 0x80 || (b2 & 0xc0) !== 0x80 || (b3 & 0xc0) !== 0x80) return null;
      const cp = ((b0 & 0x07) << 18) | ((b1 & 0x3f) << 12) | ((b2 & 0x3f) << 6) | (b3 & 0x3f);
      if (cp < 0x10000 || cp > 0x10ffff) return null;
      const offset = cp - 0x10000;
      out += String.fromCharCode(0xd800 + (offset >> 10), 0xdc00 + (offset & 0x3ff));
    } else {
      return null;
    }
  }
  return out;
}

function hasEligibleDaybreakCodexHome(codexDir: string, nowSec: number): boolean {
  try {
    const auth: unknown = JSON.parse(readFileSync(join(codexDir, "auth.json"), "utf8"));
    if (!isPlainObject(auth) || auth.auth_mode !== "chatgpt" || auth.OPENAI_API_KEY) return false;
    const tokens = auth.tokens;
    if (!isPlainObject(tokens)) return false;
    const token = tokens.access_token;
    const accountId = tokens.account_id;
    if (typeof token !== "string" || typeof accountId !== "string" || accountId.trim().length === 0) {
      return false;
    }
    const parts = token.split(".");
    if (parts.length !== 3) return false;
    if (!JWT_SEGMENT_RE.test(parts[0]!) || !JWT_SEGMENT_RE.test(parts[1]!) || !JWT_SEGMENT_RE.test(parts[2]!)) {
      return false;
    }
    const headerStr = decodeBase64UrlToUtf8(parts[0]!);
    const payloadStr = decodeBase64UrlToUtf8(parts[1]!);
    if (headerStr === null || payloadStr === null) return false;
    const header: unknown = JSON.parse(headerStr);
    const claims: unknown = JSON.parse(payloadStr);
    if (!isPlainObject(header) || header.alg !== "RS256" || !isPlainObject(claims)) return false;
    if (claims.iss !== "https://auth.openai.com") return false;
    if (typeof claims.exp !== "number" || !Number.isFinite(claims.exp) || claims.exp <= nowSec) return false;
    if (
      claims.nbf !== undefined &&
      (typeof claims.nbf !== "number" || !Number.isFinite(claims.nbf) || claims.nbf > nowSec)
    ) {
      return false;
    }
    if (typeof claims.session_id !== "string" || claims.session_id.trim().length === 0) return false;
    const account = claims["https://api.openai.com/auth"];
    if (!isPlainObject(account) || account.chatgpt_account_id !== accountId) return false;
    const methods = account.amr ?? claims.amr;
    if (!Array.isArray(methods)) return false;
    let hasHwk = false;
    for (const method of methods) {
      if (typeof method !== "string") return false;
      if (method === "hwk") hasHwk = true;
    }
    if (!hasHwk) return false;

    const modelsDoc: unknown = JSON.parse(readFileSync(join(codexDir, "models_cache.json"), "utf8"));
    if (!isPlainObject(modelsDoc) || !Array.isArray(modelsDoc.models)) return false;
    for (const model of modelsDoc.models) {
      if (!isPlainObject(model) || typeof model.slug !== "string" || model.slug.length === 0) continue;
      const programs = model.available_access_programs;
      if (!isPlainObject(programs) || programs.daybreak_availability !== "available") continue;
      if (!Array.isArray(programs.cyber)) continue;
      if (programs.cyber.includes("daybreak_blue") || programs.cyber.includes("daybreak_red")) {
        return true;
      }
    }
    return false;
  } catch {
    return false;
  }
}

/**
 * Checks whether a Codex home on this machine has a hardware-key ChatGPT sign-in
 * (`amr` includes `"hwk"`) and Daybreak model access (`daybreak_blue` or
 * `daybreak_red`), matching `paseo-daybreak/server/auth.mts`. Used to decide the
 * initial `enabled` flag when seeding the bundled `paseo-daybreak` plugin for
 * the first time.
 */
export function detectDaybreakSession(
  env: Record<string, string | undefined> = process.env,
  home?: string,
  paseoHome?: string,
  nowSec: number = Date.now() / 1000,
): boolean {
  const candidates: string[] = [];
  const seen = new Set<string>();
  const addCandidate = (dir: string): void => {
    if (dir.length === 0 || !isAbsolutePath(dir) || seen.has(dir)) return;
    seen.add(dir);
    candidates.push(dir);
  };

  if (!env.CODEX_API_KEY && !env.OPENAI_API_KEY) {
    let homeDir = home ?? env.HOME;
    if (homeDir === undefined) {
      try {
        homeDir = homedir();
      } catch {
        homeDir = "";
      }
    }
    const defaultCodex = env.CODEX_HOME || (homeDir.length > 0 ? join(homeDir, ".codex") : "");
    addCandidate(defaultCodex);
  }

  if (paseoHome && paseoHome.length > 0) {
    const subsHomes = join(resolve(paseoHome), "paseo-subscriptions", "data", "homes");
    if (existsSync(subsHomes)) {
      try {
        for (const entry of readdirSync(subsHomes)) {
          const full = join(subsHomes, entry);
          try {
            if (lstatSync(full).isDirectory()) {
              addCandidate(full);
            }
          } catch {
            // Skip unreadable entries.
          }
        }
      } catch {
        // Ignore unreadable subscriptions homes directory.
      }
    }
  }

  for (const dir of candidates) {
    if (hasEligibleDaybreakCodexHome(dir, nowSec)) return true;
  }
  return false;
}

/**
 * Checks whether the `sortie` CLI binary is present on PATH or in standard
 * user/system bin directories. Used to decide the initial `enabled` flag when
 * seeding the bundled `sortie` plugin for the first time.
 */
export function detectSortieBinary(
  env: Record<string, string | undefined> = process.env,
  home?: string,
  platform: string = process.platform,
  systemDirs?: string[],
): boolean {
  const isWin = platform === "win32";
  const exeNames = isWin ? ["sortie.exe", "sortie.cmd", "sortie.bat"] : ["sortie"];
  const rawPath = env.PATH ?? env.Path ?? "";
  const sep = isWin ? ";" : ":";
  const dirs: string[] = [];
  const seen = new Set<string>();
  const addDir = (dir: string): void => {
    const cleaned = isWin ? dir.trim().replace(/^"+|"+$/g, "") : dir.trim();
    if (cleaned.length === 0 || seen.has(cleaned)) return;
    seen.add(cleaned);
    dirs.push(cleaned);
  };

  for (const part of rawPath.split(sep)) {
    addDir(part);
  }

  let homeDir = home;
  if (homeDir === undefined) {
    try {
      homeDir = homedir();
    } catch {
      homeDir = "";
    }
  }
  if (homeDir.length > 0) {
    addDir(join(homeDir, ".local", "bin"));
  }
  if (!isWin) {
    for (const dir of systemDirs ?? ["/usr/local/bin", "/opt/homebrew/bin"]) {
      addDir(dir);
    }
  }

  for (const dir of dirs) {
    for (const exe of exeNames) {
      const candidate = join(dir, exe);
      try {
        const st = statSync(candidate);
        if (st.isFile() && (isWin || (st.mode & 0o111) !== 0)) {
          return true;
        }
      } catch {
        // Missing or unreadable candidate.
      }
    }
  }
  return false;
}

export interface SyncBundledPluginsResult {
  seeded: string[];
  updated: string[];
  unchanged: string[];
  skippedUser: string[];
  skippedRemoved: string[];
  warnings: string[];
  changed: boolean;
}

interface BundledPluginSource {
  optional: boolean;
  id: string;
  sourceDir: string;
}

interface BundledMarkerData {
  version: number;
  id: string;
  tag: string;
  digest: string;
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function ensurePrivateDir(dirPath: string): void {
  if (!existsSync(dirPath)) {
    mkdirSync(dirPath, { recursive: true, mode: 0o700 });
    if (!IS_WIN) {
      try {
        chmodSync(dirPath, 0o700);
      } catch {
        // Ignore on filesystems that do not support POSIX modes.
      }
    }
  }
}

function writePrivateFile(filePath: string, content: string): void {
  ensurePrivateDir(dirname(filePath));
  const draft = `${filePath}.${process.pid}.${Date.now()}`;
  try {
    writeFileSync(draft, content, { flag: "wx", mode: 0o600 });
    if (!IS_WIN) chmodSync(draft, 0o600);
    flushFile(draft);
    renameSync(draft, filePath);
    flushDir(dirname(filePath));
  } catch (error) {
    rmSync(draft, { force: true });
    throw error;
  }
}

/**
 * Recovers interrupted bundled-plugin swaps before evaluating whether a plugin
 * was removed by the user. If a crash happened between moving target -> .old
 * and moving .stage -> target, restore the backup so the plugin is never
 * misclassified as user-removed.
 */
function recoverInterruptedSwaps(pluginsDir: string, bundledIds: string[]): void {
  if (!existsSync(pluginsDir)) return;
  let entries: string[];
  try {
    entries = readdirSync(pluginsDir);
  } catch {
    return;
  }
  const bundledSet = new Set(bundledIds);
  for (const id of bundledSet) {
    const targetDir = join(pluginsDir, id);
    const oldPrefix = `.${id}.old.`;
    const stagePrefix = `.${id}.stage.`;
    const backups = entries.filter((name) => name.startsWith(oldPrefix)).sort();
    const stages = entries.filter((name) => name.startsWith(stagePrefix));

    if (!existsSync(targetDir) && backups.length > 0) {
      const candidate = join(pluginsDir, backups[backups.length - 1]!);
      try {
        if (lstatSync(candidate).isDirectory()) {
          renameSync(candidate, targetDir);
          flushDir(pluginsDir);
          backups.pop();
        }
      } catch {
        // Leave backup untouched if restore fails.
      }
    }
    for (const stale of [...backups, ...stages]) {
      rmSync(join(pluginsDir, stale), { recursive: true, force: true });
    }
  }
}

function discoverBundledPlugins(releaseDir: string): BundledPluginSource[] {
  const bundledRoot = join(releaseDir, "plugins");
  if (!existsSync(bundledRoot)) return [];
  let rootStat;
  try {
    rootStat = lstatSync(bundledRoot);
  } catch {
    return [];
  }
  if (!rootStat.isDirectory()) return [];

  const found: BundledPluginSource[] = [];
  const seen = new Set<string>();
  const entries = readdirSync(bundledRoot).sort();
  for (const name of entries) {
    const sourceDir = join(bundledRoot, name);
    let stat;
    try {
      stat = lstatSync(sourceDir);
    } catch {
      continue;
    }
    if (!stat.isDirectory()) continue;
    const manifestPath = join(sourceDir, "paseo-plugin.json");
    if (!existsSync(manifestPath)) continue;
    let parsed: unknown;
    try {
      if (!lstatSync(manifestPath).isFile()) continue;
      parsed = JSON.parse(readFileSync(manifestPath, "utf8"));
    } catch {
      continue;
    }
    if (!isPlainObject(parsed)) continue;
    const id = parsed.id;
    if (typeof id !== "string" || !PLUGIN_ID_RE.test(id)) continue;
    if (parsed.optional !== undefined && typeof parsed.optional !== "boolean") continue;
    const optional = parsed.optional === true;
    // Staged opt-ins are hidden from launchers that enable every new bundle.
    if (name.startsWith(".") && !(optional && name === "." + id)) continue;
    if (seen.has(id)) continue;
    seen.add(id);
    found.push({ id, sourceDir, optional });
  }
  return found;
}

function hashTreeInto(rootDir: string, prefix: string, hash: ReturnType<typeof createHash>): void {
  const names = readdirSync(rootDir).sort();
  for (const name of names) {
    if (name === ".git" || name === BUNDLED_MARKER) continue;
    const full = join(rootDir, name);
    const stat = lstatSync(full);
    if (stat.isSymbolicLink()) continue;
    const rel = prefix.length > 0 ? `${prefix}/${name}` : name;
    if (stat.isDirectory()) {
      hash.update(`D:${rel}\n`);
      hashTreeInto(full, rel, hash);
    } else if (stat.isFile()) {
      hash.update(`F:${rel}\n`);
      hash.update(readFileSync(full));
      hash.update("\n");
    }
  }
}

function hashPluginTree(dir: string): string {
  const hash = createHash("sha256");
  hashTreeInto(dir, "", hash);
  return hash.digest("hex");
}

function copyTree(srcDir: string, destDir: string): void {
  mkdirSync(destDir, { recursive: true });
  const names = readdirSync(srcDir).sort();
  for (const name of names) {
    if (name === ".git" || name === BUNDLED_MARKER) continue;
    const src = join(srcDir, name);
    const stat = lstatSync(src);
    if (stat.isSymbolicLink()) continue;
    const dest = join(destDir, name);
    if (stat.isDirectory()) {
      copyTree(src, dest);
    } else if (stat.isFile()) {
      copyFileSync(src, dest);
    }
  }
}

function readMarker(markerPath: string): Partial<BundledMarkerData> | null {
  try {
    const parsed: unknown = JSON.parse(readFileSync(markerPath, "utf8"));
    if (!isPlainObject(parsed)) return null;
    return {
      version: typeof parsed.version === "number" ? parsed.version : undefined,
      id: typeof parsed.id === "string" ? parsed.id : undefined,
      tag: typeof parsed.tag === "string" ? parsed.tag : undefined,
      digest: typeof parsed.digest === "string" ? parsed.digest : undefined,
    };
  } catch {
    return null;
  }
}

function readSeededSet(statePath: string): { ids: Set<string>; existed: boolean } {
  if (!existsSync(statePath)) return { ids: new Set<string>(), existed: false };
  try {
    const parsed: unknown = JSON.parse(readFileSync(statePath, "utf8"));
    const ids = new Set<string>();
    if (isPlainObject(parsed) && Array.isArray(parsed.seeded)) {
      for (const item of parsed.seeded) {
        if (typeof item === "string" && PLUGIN_ID_RE.test(item)) ids.add(item);
      }
    }
    return { ids, existed: true };
  } catch {
    return { ids: new Set<string>(), existed: true };
  }
}

function readManagedSourceIds(sourcesPath: string): Set<string> {
  const ids = new Set<string>();
  if (!existsSync(sourcesPath)) return ids;
  try {
    const parsed: unknown = JSON.parse(readFileSync(sourcesPath, "utf8"));
    if (isPlainObject(parsed)) {
      for (const key of Object.keys(parsed)) ids.add(key);
    }
  } catch {
    // Leave unreadable sources.json untouched.
  }
  return ids;
}

function installPluginAtomic(
  pluginsDir: string,
  id: string,
  sourceDir: string,
  targetDir: string,
  marker: BundledMarkerData,
): void {
  const stageDir = join(pluginsDir, `.${id}.stage.${process.pid}`);
  const backupDir = join(pluginsDir, `.${id}.old.${process.pid}`);
  rmSync(stageDir, { recursive: true, force: true });
  rmSync(backupDir, { recursive: true, force: true });
  let movedOld = false;
  try {
    copyTree(sourceDir, stageDir);
    writeFileSync(join(stageDir, BUNDLED_MARKER), `${JSON.stringify(marker, null, 2)}\n`);
    flushTree(stageDir);
    if (existsSync(targetDir)) {
      renameSync(targetDir, backupDir);
      movedOld = true;
    }
    renameSync(stageDir, targetDir);
    flushDir(pluginsDir);
    if (movedOld) rmSync(backupDir, { recursive: true, force: true });
  } catch (error) {
    rmSync(stageDir, { recursive: true, force: true });
    if (movedOld && existsSync(backupDir) && !existsSync(targetDir)) {
      try {
        renameSync(backupDir, targetDir);
      } catch {
        // Keep the original error.
      }
    }
    throw error;
  }
}

function defaultPaseoConfig(): Record<string, unknown> {
  return {
    version: 1,
    daemon: {
      listen: "127.0.0.1:6767",
      cors: {
        allowedOrigins: ["https://app.paseo.sh"],
      },
      relay: {
        enabled: false,
      },
    },
    app: {
      baseUrl: "https://app.paseo.sh",
    },
  };
}

/**
 * Seeds and refreshes TurboPaseo's bundled plugins into `<paseoHome>/plugins/<id>/`
 * and registers newly seeded directory plugins in `<paseoHome>/config.json`.
 */
export function syncBundledPlugins(options: SyncBundledPluginsOptions): SyncBundledPluginsResult {
  const seeded: string[] = [];
  const updated: string[] = [];
  const unchanged: string[] = [];
  const skippedUser: string[] = [];
  const skippedRemoved: string[] = [];
  const warnings: string[] = [];

  const bundled = discoverBundledPlugins(options.releaseDir);
  if (bundled.length === 0) {
    return { seeded, updated, unchanged, skippedUser, skippedRemoved, warnings, changed: false };
  }

  const paseoHome = resolve(options.paseoHome);
  const pluginsDir = join(paseoHome, "plugins");
  const seededStatePath = join(pluginsDir, SEEDED_STATE_FILE);
  const sourcesPath = join(pluginsDir, "sources.json");
  const configPath = join(paseoHome, "config.json");

  recoverInterruptedSwaps(pluginsDir, bundled.map((item) => item.id));

  const { ids: seededSet, existed: seededStateExisted } = readSeededSet(seededStatePath);
  const initialSeededKey = [...seededSet].sort().join("\n");
  const managedIds = readManagedSourceIds(sourcesPath);

  const configExists = existsSync(configPath);
  let configObj: Record<string, unknown> | null = null;
  let configParseError = false;
  if (configExists) {
    try {
      const parsed: unknown = JSON.parse(readFileSync(configPath, "utf8").replace(/^\uFEFF/, ""));
      if (isPlainObject(parsed)) {
        configObj = parsed;
      } else {
        configParseError = true;
        warnings.push(`left ${configPath} unchanged (expected a JSON object)`);
      }
    } catch {
      configParseError = true;
      warnings.push(`left ${configPath} unchanged (invalid JSON)`);
    }
  }

  const existingConfigPlugins: Record<string, unknown> =
    configObj !== null && isPlainObject(configObj.plugins) ? configObj.plugins : {};
  const newConfigEntries: Array<{ id: string; path: string; optional: boolean }> = [];

  for (const plugin of bundled) {
    const { id, sourceDir } = plugin;
    const targetDir = join(pluginsDir, id);
    const targetResolved = resolve(targetDir);
    const dirExists = existsSync(targetDir);
    const markerPath = join(targetDir, BUNDLED_MARKER);
    const hasMarker = dirExists && existsSync(markerPath);
    const wasSeeded = seededSet.has(id);
    const inSources = managedIds.has(id);
    const rawConfigEntry = existingConfigPlugins[id];
    const configEntry = isPlainObject(rawConfigEntry) ? rawConfigEntry : undefined;
    const configPathValue =
      configEntry !== undefined && typeof configEntry.path === "string" && configEntry.path.length > 0
        ? resolve(configEntry.path)
        : undefined;
    const configPointsToTarget = configPathValue !== undefined && configPathValue === targetResolved;

    // 1. Never overwrite a user-installed plugin (managed git/npm, un-marked dir, or external path).
    if (inSources || (dirExists && !hasMarker) || (configEntry !== undefined && !configPointsToTarget)) {
      skippedUser.push(id);
      continue;
    }

    // 2. Respect user removals (deleted directory or removed from config.json via Paseo).
    if (wasSeeded && (!dirExists || (configExists && !configParseError && configEntry === undefined))) {
      skippedRemoved.push(id);
      continue;
    }

    const digest = hashPluginTree(sourceDir);
    const nextMarker: BundledMarkerData = { version: 1, id, tag: options.tag, digest };

    // 3. Refresh an existing TurboPaseo-bundled plugin.
    if (dirExists && hasMarker) {
      const currentMarker = readMarker(markerPath);
      const filesMatch = currentMarker?.tag === options.tag && currentMarker?.digest === digest;
      const needsConfig = !configParseError && !configPointsToTarget;
      seededSet.add(id);
      if (filesMatch && !needsConfig) {
        unchanged.push(id);
        continue;
      }
      if (!filesMatch) {
        installPluginAtomic(pluginsDir, id, sourceDir, targetDir, nextMarker);
      }
      if (needsConfig) {
        newConfigEntries.push({ id, path: targetResolved, optional: plugin.optional });
      }
      updated.push(id);
      continue;
    }

    // 4. Fresh seed.
    ensurePrivateDir(paseoHome);
    ensurePrivateDir(pluginsDir);
    installPluginAtomic(pluginsDir, id, sourceDir, targetDir, nextMarker);
    if (!configParseError) {
      newConfigEntries.push({ id, path: targetResolved, optional: plugin.optional });
    }
    seededSet.add(id);
    seeded.push(id);
  }

  // Commit config.json BEFORE .turbopaseo-seeded.json so a crash or error on
  // config write never leaves a plugin marked as seeded while absent from
  // config.json (which would falsely count as user-removed on the next sync).
  // Re-read config.json under a lock immediately before merging to minimize
  // lost-update races against concurrent config writers.
  if (newConfigEntries.length > 0 && !configParseError) {
    ensurePrivateDir(paseoHome);
    const configLock = acquireLockFile(join(paseoHome, ".turbopaseo-config.lock"), {
      label: configPath,
    });
    try {
      let latestConfigObj: Record<string, unknown> | null = null;
      let latestParseError = false;
      if (existsSync(configPath)) {
        try {
          const parsed: unknown = JSON.parse(readFileSync(configPath, "utf8").replace(/^\uFEFF/, ""));
          if (isPlainObject(parsed)) {
            latestConfigObj = parsed;
          } else {
            latestParseError = true;
            warnings.push(`left ${configPath} unchanged (expected a JSON object)`);
          }
        } catch {
          latestParseError = true;
          warnings.push(`left ${configPath} unchanged (invalid JSON)`);
        }
      }
      if (!latestParseError) {
        const baseConfig: Record<string, unknown> = latestConfigObj !== null ? { ...latestConfigObj } : defaultPaseoConfig();
        const mergedPlugins: Record<string, unknown> = isPlainObject(baseConfig.plugins)
          ? { ...baseConfig.plugins }
          : {};
        let sortieAvailable: boolean | undefined;
        let daybreakAvailable: boolean | undefined;
        const defaultEnabledFor = (id: string): boolean => {
          if (id === "sortie") {
            if (sortieAvailable === undefined) {
              sortieAvailable = options.hasSortieBinary
                ? options.hasSortieBinary()
                : detectSortieBinary();
            }
            return sortieAvailable;
          }
          if (id === "paseo-daybreak") {
            if (daybreakAvailable === undefined) {
              daybreakAvailable = options.hasDaybreakSession
                ? options.hasDaybreakSession()
                : detectDaybreakSession(process.env, undefined, paseoHome);
            }
            return daybreakAvailable;
          }
          return true;
        };
        for (const entry of newConfigEntries) {
          if (mergedPlugins[entry.id] === undefined) {
            mergedPlugins[entry.id] = {
              source: "directory",
              path: entry.path,
              enabled: !entry.optional && defaultEnabledFor(entry.id),
            };
          }
        }
        baseConfig.plugins = mergedPlugins;
        if (baseConfig.pluginsEnabled === undefined) {
          baseConfig.pluginsEnabled = true;
        }
        writePrivateFile(configPath, `${JSON.stringify(baseConfig, null, 2)}\n`);
      }
    } finally {
      configLock.release();
    }
  }

  const nextSeededList = [...seededSet].sort();
  const nextSeededKey = nextSeededList.join("\n");
  const shouldWriteState =
    (seededSet.size > 0 && (!seededStateExisted || nextSeededKey !== initialSeededKey)) ||
    (skippedUser.length > 0 && !seededStateExisted && !configParseError);
  if (shouldWriteState) {
    ensurePrivateDir(paseoHome);
    ensurePrivateDir(pluginsDir);
    writePrivateFile(
      seededStatePath,
      `${JSON.stringify({ version: 1, seeded: nextSeededList }, null, 2)}\n`,
    );
  }

  return {
    seeded,
    updated,
    unchanged,
    skippedUser,
    skippedRemoved,
    warnings,
    changed: seeded.length > 0 || updated.length > 0,
  };
}
