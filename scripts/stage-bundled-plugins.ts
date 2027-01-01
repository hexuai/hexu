#!/usr/bin/env node
// Stages bundled Paseo plugins from `plugins/` into a release payload directory,
// keeping runtime source, manifests and icons while omitting git metadata, tests and dev files.
//   stage-bundled-plugins.ts <src-dir> <dest-dir>
import { copyFileSync, existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { stageSubscriptionImport } from "./stage-subscription-import.ts";

const PLUGIN_ID_RE = /^[a-z][a-z0-9-]*$/;
const TOP_LEVEL_FILES = new Set([
  "paseo-plugin.json",
  "index.hexu.ts",
  "index.hexu.tsx",
  "index.client.ts",
  "index.client.tsx",
  "index.client.js",
  "index.client.jsx",
  "index.server.ts",
  "index.server.tsx",
  "package.json",
  "LICENSE",
  "OVERVIEW.md",
]);
const OVERVIEW_LOCALE_RE = /^OVERVIEW\.[A-Za-z0-9_-]+\.md$/;
const CODE_DIRS = ["client", "server", "shared", "src"] as const;
const SKIP_DIRS = new Set([".git", "node_modules", "tests", "__tests__", "testing"]);
const TEST_FILE_RE = /\.(?:test|spec|test-support)\.[^.]+$/;

interface PluginManifest {
  id?: unknown;
  icon?: unknown;
}

function isRelativeInside(root: string, target: string): boolean {
  const rel = relative(root, target);
  return rel !== "" && rel !== ".." && !rel.startsWith(`..${sep}`) && !isAbsolute(rel);
}

function copyCodeTree(srcDir: string, destDir: string): number {
  let copied = 0;
  const names = readdirSync(srcDir).sort();
  for (const name of names) {
    if (name.startsWith(".") || SKIP_DIRS.has(name)) continue;
    const srcPath = join(srcDir, name);
    const stat = lstatSync(srcPath);
    if (stat.isSymbolicLink()) continue;
    const destPath = join(destDir, name);
    if (stat.isDirectory()) {
      copied += copyCodeTree(srcPath, destPath);
    } else if (stat.isFile()) {
      if (TEST_FILE_RE.test(name)) continue;
      mkdirSync(dirname(destPath), { recursive: true });
      copyFileSync(srcPath, destPath);
      copied++;
    }
  }
  return copied;
}

export function stageBundledPlugins(srcRoot: string, destRoot: string): string[] {
  const resolvedSrc = resolve(srcRoot);
  const resolvedDest = resolve(destRoot);
  if (!existsSync(resolvedSrc)) {
    throw new Error(`Bundled plugins source directory does not exist: ${resolvedSrc}`);
  }
  rmSync(resolvedDest, { recursive: true, force: true });
  mkdirSync(resolvedDest, { recursive: true });

  const staged: string[] = [];
  const seen = new Set<string>();
  const entries = readdirSync(resolvedSrc).sort();

  for (const entry of entries) {
    if (entry.startsWith(".")) continue;
    const pluginDir = join(resolvedSrc, entry);
    const stat = lstatSync(pluginDir);
    if (!stat.isDirectory()) continue;

    const children = readdirSync(pluginDir);
    if (children.length === 0) {
      throw new Error(
        `Bundled plugin directory "${entry}" is empty; initialize submodules with: git submodule update --init`,
      );
    }

    const manifestPath = join(pluginDir, "paseo-plugin.json");
    if (!existsSync(manifestPath) || !lstatSync(manifestPath).isFile()) continue;

    const manifest = JSON.parse(readFileSync(manifestPath, "utf8")) as PluginManifest;
    if (typeof manifest.id !== "string" || !PLUGIN_ID_RE.test(manifest.id)) {
      throw new Error(`Invalid plugin id in ${manifestPath}`);
    }
    if (seen.has(manifest.id)) {
      throw new Error(`Duplicate bundled plugin id "${manifest.id}" in ${pluginDir}`);
    }
    seen.add(manifest.id);

    const outDir = join(resolvedDest, manifest.id);
    mkdirSync(outDir, { recursive: true });

    for (const name of children.sort()) {
      if (!TOP_LEVEL_FILES.has(name) && !OVERVIEW_LOCALE_RE.test(name)) continue;
      const srcPath = join(pluginDir, name);
      const fileStat = lstatSync(srcPath);
      if (!fileStat.isFile() || fileStat.isSymbolicLink()) continue;
      copyFileSync(srcPath, join(outDir, name));
    }

    for (const dirName of CODE_DIRS) {
      const codeDir = join(pluginDir, dirName);
      if (!existsSync(codeDir)) continue;
      const dirStat = lstatSync(codeDir);
      if (!dirStat.isDirectory() || dirStat.isSymbolicLink()) continue;
      copyCodeTree(codeDir, join(outDir, dirName));
    }

    if (typeof manifest.icon === "string" && manifest.icon.length > 0) {
      const iconSrc = resolve(pluginDir, manifest.icon);
      if (isRelativeInside(pluginDir, iconSrc) && existsSync(iconSrc)) {
        const iconStat = lstatSync(iconSrc);
        if (iconStat.isFile() && !iconStat.isSymbolicLink()) {
          const iconDest = resolve(outDir, manifest.icon);
          mkdirSync(dirname(iconDest), { recursive: true });
          copyFileSync(iconSrc, iconDest);
        }
      }
    }

    if (manifest.id === "paseo-subscriptions") stageSubscriptionImport(outDir);
    staged.push(manifest.id);
  }

  return staged;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [srcDir, destDir] = process.argv.slice(2);
  if (!srcDir || !destDir) {
    throw new Error("usage: stage-bundled-plugins.ts <src-dir> <dest-dir>");
  }
  const staged = stageBundledPlugins(srcDir, destDir);
  console.log(`staged ${staged.length} bundled plugins: ${staged.join(", ")}`);
}
