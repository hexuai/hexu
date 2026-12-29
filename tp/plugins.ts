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
  writeFileSync,
} from "node:fs";
import { dirname, join, resolve } from "node:path";
import { flushFile, flushTree } from "./files.ts";

export const BUNDLED_MARKER = ".turbopaseo-bundled";
export const SEEDED_STATE_FILE = ".turbopaseo-seeded.json";

const PLUGIN_ID_RE = /^[a-z][a-z0-9-]*$/;
const IS_WIN = process.platform === "win32";

export interface SyncBundledPluginsOptions {
  releaseDir: string;
  paseoHome: string;
  tag: string;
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
  const draft = `${filePath}.${process.pid}`;
  try {
    writeFileSync(draft, content, { mode: 0o600 });
    if (!IS_WIN) chmodSync(draft, 0o600);
    flushFile(draft);
    renameSync(draft, filePath);
  } catch (error) {
    rmSync(draft, { force: true });
    throw error;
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
    if (name.startsWith(".")) continue;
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
    if (seen.has(id)) continue;
    seen.add(id);
    found.push({ id, sourceDir });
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
  const newConfigEntries: Array<{ id: string; path: string }> = [];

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
        newConfigEntries.push({ id, path: targetResolved });
      }
      updated.push(id);
      continue;
    }

    // 4. Fresh seed.
    ensurePrivateDir(paseoHome);
    ensurePrivateDir(pluginsDir);
    installPluginAtomic(pluginsDir, id, sourceDir, targetDir, nextMarker);
    if (!configParseError) {
      newConfigEntries.push({ id, path: targetResolved });
    }
    seededSet.add(id);
    seeded.push(id);
  }

  const nextSeededList = [...seededSet].sort();
  const nextSeededKey = nextSeededList.join("\n");
  if (seededSet.size > 0 && (!seededStateExisted || nextSeededKey !== initialSeededKey)) {
    ensurePrivateDir(paseoHome);
    ensurePrivateDir(pluginsDir);
    writePrivateFile(
      seededStatePath,
      `${JSON.stringify({ version: 1, seeded: nextSeededList }, null, 2)}\n`,
    );
  }

  if (newConfigEntries.length > 0 && !configParseError) {
    ensurePrivateDir(paseoHome);
    const baseConfig: Record<string, unknown> = configObj !== null ? { ...configObj } : defaultPaseoConfig();
    const mergedPlugins: Record<string, unknown> = isPlainObject(baseConfig.plugins)
      ? { ...baseConfig.plugins }
      : {};
    for (const entry of newConfigEntries) {
      if (mergedPlugins[entry.id] === undefined) {
        mergedPlugins[entry.id] = {
          source: "directory",
          path: entry.path,
          enabled: true,
        };
      }
    }
    baseConfig.plugins = mergedPlugins;
    if (baseConfig.pluginsEnabled === undefined) {
      baseConfig.pluginsEnabled = true;
    }
    writePrivateFile(configPath, `${JSON.stringify(baseConfig, null, 2)}\n`);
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
