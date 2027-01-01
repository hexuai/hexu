#!/usr/bin/env bun
// Verifies TurboPaseo documentation structure, relative links, anchors, indexes, unique basenames,
// and standing-doc word-count budgets (`scripts/doc-budgets.manifest.json`).
//
//   bun scripts/verify-docs.ts           run all checks (exit non-zero on any failure)
//   bun scripts/verify-docs.ts --list    also print word counts against target/ceiling budgets

import { existsSync, lstatSync, readFileSync } from "node:fs";
import { basename, dirname, join, relative, resolve } from "node:path";

export interface DocBudgetEntry {
  readonly target: number;
  readonly ceiling: number;
}

export interface BudgetRow {
  readonly file: string;
  readonly words: number;
  readonly target: number;
  readonly ceiling: number;
  readonly status: "ok" | "over-target" | "over-ceiling";
}

export interface DocsAudit {
  readonly checkedFiles: number;
  readonly budgetRows: readonly BudgetRow[];
  readonly failures: readonly string[];
}

const DEFAULT_ROOT = resolve(import.meta.dir, "..");
const SUBTREE_INDEX_DIRS = ["docs/subsystems", "docs/cookbook", "docs/guidelines"] as const;
const LINE_REF_RE = /^L\d+(?:-L?\d+)?$/i;

/** Count whitespace-delimited words using `wc -w` semantics. */
export function countWords(text: string): number {
  return text.split(/\s+/).filter(Boolean).length;
}

/** GitHub heading anchors plus explicit `<a id="...">` / `<a name="...">` targets in Markdown. */
export function markdownAnchors(markdown: string): Set<string> {
  const seen = new Set<string>();
  const stripped = markdown.replace(/^```[\s\S]*?^```/gm, "");
  for (const [, heading] of stripped.matchAll(/^#{1,6} +(.+)$/gm)) {
    const text = heading.replace(/\[([^\]]*)\]\([^)]*\)/g, "$1").trim().toLowerCase();
    const slug = text.replace(/[^\p{L}\p{N}\s_-]/gu, "").replace(/\s/g, "-");
    let unique = slug;
    for (let n = 1; seen.has(unique); n++) unique = `${slug}-${n}`;
    seen.add(unique);
  }
  for (const [, id] of stripped.matchAll(/<a\b[^>]*\b(?:id|name)=["']([^"']+)["']/gi)) {
    seen.add(id);
  }
  return seen;
}

/** Parse submodule paths from `.gitmodules` so submodules are never treated as repo-owned docs. */
export function readSubmodulePaths(root: string): string[] {
  const gitmodules = join(root, ".gitmodules");
  if (!existsSync(gitmodules)) return [];
  const text = readFileSync(gitmodules, "utf8");
  const paths: string[] = [];
  for (const [, p] of text.matchAll(/^\s*path\s*=\s*(.+?)\s*$/gm)) {
    paths.push(p.replaceAll("\\", "/").replace(/\/+$/, ""));
  }
  return paths;
}

function isUnderAny(relPath: string, prefixes: readonly string[]): boolean {
  return prefixes.some((prefix) => relPath === prefix || relPath.startsWith(`${prefix}/`));
}

function normalizeRel(root: string, absPath: string): string {
  return relative(root, absPath).replaceAll("\\", "/");
}

function scanGlob(root: string, pattern: string): string[] {
  const out: string[] = [];
  for (const match of new Bun.Glob(pattern).scanSync({ cwd: root, dot: false })) {
    const rel = match.replaceAll("\\", "/");
    const abs = join(root, rel);
    const stat = lstatSync(abs, { throwIfNoEntry: false });
    if (stat && !stat.isSymbolicLink() && stat.isFile()) out.push(rel);
  }
  return out;
}

/** Discover maintained repo-owned Markdown files (excluding submodules, build outputs, and vendored crates). */
export function discoverMaintainedDocs(root: string): string[] {
  const submodules = readSubmodulePaths(root);
  const patterns = [
    "README.md",
    "AGENTS.md",
    "docs/**/*.md",
    "examples/plugins/README.md",
    "native/tpui/*/README.md",
    "native/xterm/README.md",
    "plugins/*/README.md",
    "scripts/*/README.md",
  ];
  const files = new Set<string>();
  for (const pattern of patterns) {
    for (const rel of scanGlob(root, pattern)) {
      if (isUnderAny(rel, submodules)) continue;
      files.add(rel);
    }
  }
  return [...files].sort();
}

/** Discover maintained `AGENTS.md` files that must carry an entry in `doc-budgets.manifest.json`. */
export function discoverAgentsDocs(root: string): string[] {
  const submodules = readSubmodulePaths(root);
  const excludedPrefixes = [
    ...submodules,
    "builds",
    "dist",
    "work",
    ".scratch",
    "node_modules",
    "target",
    "native/tpui/target",
    "native/tpui/vendor",
    "native/xterm/upstream",
  ];
  const found = new Set<string>();
  for (const pattern of ["AGENTS.md", "**/AGENTS.md"]) {
    for (const rel of scanGlob(root, pattern)) {
      if (isUnderAny(rel, excludedPrefixes)) continue;
      found.add(rel);
    }
  }
  return [...found].sort();
}

function isExternalUrl(url: string): boolean {
  return /^(?:[a-z][a-z0-9+.-]*:|\/\/|\/)/i.test(url);
}

function extractRelativeLinks(markdown: string): string[] {
  const html = Bun.markdown.html(markdown);
  const urls: string[] = [];
  for (const [, raw] of html.matchAll(/ (?:href|src|srcset)="([^"]+)"/g)) {
    const url = raw.replaceAll("&amp;", "&").trim();
    if (!url || isExternalUrl(url)) continue;
    urls.push(url);
  }
  return urls;
}

function isValidBudgetEntry(value: unknown): value is DocBudgetEntry {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return false;
  const rec = value as Record<string, unknown>;
  return (
    typeof rec.target === "number" &&
    typeof rec.ceiling === "number" &&
    Number.isInteger(rec.target) &&
    Number.isInteger(rec.ceiling) &&
    rec.target > 0 &&
    rec.ceiling >= rec.target
  );
}

/** Run all documentation checks against `root` and return structured results. */
export function verifyDocs(root: string = DEFAULT_ROOT): DocsAudit {
  const failures: string[] = [];
  const budgetRows: BudgetRow[] = [];
  const maintained = discoverMaintainedDocs(root);
  const anchorCache = new Map<string, Set<string>>();

  const getAnchors = (absPath: string): Set<string> => {
    let set = anchorCache.get(absPath);
    if (!set) {
      set = markdownAnchors(readFileSync(absPath, "utf8"));
      anchorCache.set(absPath, set);
    }
    return set;
  };

  // 1. Check relative links, line-number fragments, and heading anchors; collect index targets.
  const linksBySource = new Map<string, Set<string>>();
  for (const rel of maintained) {
    const abs = join(root, rel);
    const content = readFileSync(abs, "utf8");
    const targets = new Set<string>();
    linksBySource.set(rel, targets);

    for (const url of extractRelativeLinks(content)) {
      const hashIdx = url.indexOf("#");
      const rawPath = (hashIdx === -1 ? url : url.slice(0, hashIdx)).split("?")[0];
      const rawFragment = hashIdx === -1 ? null : url.slice(hashIdx + 1).split("?")[0];

      let decodedPath = rawPath;
      try {
        decodedPath = decodeURIComponent(rawPath);
      } catch {
        failures.push(`${rel}: malformed percent-encoding in link "${url}"`);
        continue;
      }

      const targetAbs = decodedPath ? resolve(dirname(abs), decodedPath) : abs;
      const targetRel = normalizeRel(root, targetAbs);
      if (!existsSync(targetAbs)) {
        failures.push(`${rel}: broken relative link "${url}" (missing ${targetRel})`);
        continue;
      }
      targets.add(targetRel);

      if (rawFragment !== null) {
        let decodedFragment = rawFragment;
        try {
          decodedFragment = decodeURIComponent(rawFragment);
        } catch {
          failures.push(`${rel}: malformed fragment encoding in link "${url}"`);
          continue;
        }
        if (LINE_REF_RE.test(decodedFragment)) {
          failures.push(`${rel}: disallowed source line reference "${url}" (omit #L line numbers)`);
          continue;
        }
        if (targetAbs.endsWith(".md") && !getAnchors(targetAbs).has(decodedFragment)) {
          failures.push(`${rel}: broken anchor "${url}" (missing #${decodedFragment} in ${targetRel})`);
        }
      }
    }
  }

  // 2. Check index completeness: docs/README.md covers every docs/**/*.md,
  //    and each subtree index covers every .md inside its directory.
  const docPages = maintained.filter((rel) => rel.startsWith("docs/") && rel.endsWith(".md"));
  const rootIndexTargets = linksBySource.get("docs/README.md") ?? new Set<string>();
  for (const page of docPages) {
    if (page !== "docs/README.md" && !rootIndexTargets.has(page)) {
      failures.push(`docs/README.md: missing index link to ${page}`);
    }
  }

  for (const dir of SUBTREE_INDEX_DIRS) {
    const indexRel = `${dir}/README.md`;
    if (!existsSync(join(root, indexRel))) continue;
    const indexTargets = linksBySource.get(indexRel) ?? new Set<string>();
    const children = docPages.filter((rel) => rel.startsWith(`${dir}/`) && rel !== indexRel);
    for (const child of children) {
      if (!indexTargets.has(child)) {
        failures.push(`${indexRel}: missing index link to ${child}`);
      }
    }
  }

  // 3. Check unique basenames under docs/ (excluding README.md and AGENTS.md) to guard site/build.ts.
  const byBasename = new Map<string, string[]>();
  for (const page of docPages) {
    const name = basename(page);
    if (name === "README.md" || name === "AGENTS.md") continue;
    const list = byBasename.get(name) ?? [];
    list.push(page);
    byBasename.set(name, list);
  }
  for (const [name, paths] of byBasename) {
    if (paths.length > 1) {
      failures.push(`docs/: duplicate basename "${name}" in ${paths.join(", ")} (breaks site/build.ts lookup)`);
    }
  }

  // 4. Check word-count budgets and require every maintained AGENTS.md to be budgeted.
  const manifestRel = "scripts/doc-budgets.manifest.json";
  const manifestAbs = join(root, manifestRel);
  let manifest: Record<string, unknown> = {};
  if (!existsSync(manifestAbs)) {
    failures.push(`missing budget manifest ${manifestRel}`);
  } else {
    try {
      const parsed: unknown = JSON.parse(readFileSync(manifestAbs, "utf8"));
      if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
        failures.push(`${manifestRel}: expected a JSON object`);
      } else {
        manifest = parsed as Record<string, unknown>;
      }
    } catch (error) {
      failures.push(`${manifestRel}: invalid JSON (${String(error)})`);
    }
  }

  for (const [rel, entry] of Object.entries(manifest)) {
    if (!isValidBudgetEntry(entry)) {
      failures.push(`${manifestRel}: invalid budget entry for ${rel} (require integer 0 < target <= ceiling)`);
      continue;
    }
    const abs = join(root, rel);
    if (!existsSync(abs)) {
      failures.push(`${manifestRel}: budgeted file does not exist: ${rel}`);
      continue;
    }
    const words = countWords(readFileSync(abs, "utf8"));
    const status = words > entry.ceiling ? "over-ceiling" : words > entry.target ? "over-target" : "ok";
    budgetRows.push({ file: rel, words, target: entry.target, ceiling: entry.ceiling, status });
    if (status === "over-ceiling") {
      failures.push(`${rel}: ${words} words exceeds ceiling ${entry.ceiling} (target ${entry.target})`);
    }
  }

  for (const agentsRel of discoverAgentsDocs(root)) {
    if (!Object.hasOwn(manifest, agentsRel)) {
      failures.push(`${agentsRel}: missing word-count budget entry in ${manifestRel}`);
    }
  }

  return { checkedFiles: maintained.length, budgetRows, failures };
}

if (import.meta.main) {
  const showList = process.argv.includes("--list");
  const audit = verifyDocs(DEFAULT_ROOT);
  if (showList) {
    console.log("Doc word-count budgets:");
    for (const row of audit.budgetRows) {
      const tag = row.status === "ok" ? "OK" : row.status === "over-target" ? "OVER-TARGET" : "OVER-CEILING";
      console.log(`  ${row.file.padEnd(26)} ${String(row.words).padStart(5)} / target ${String(row.target).padStart(4)} / ceiling ${String(row.ceiling).padStart(4)}  [${tag}]`);
    }
  }
  if (audit.failures.length > 0) {
    for (const failure of audit.failures) console.error(`ERROR: ${failure}`);
    console.error(`verify-docs: ${audit.failures.length} failure(s) across ${audit.checkedFiles} files.`);
    process.exit(1);
  }
  console.log(`verify-docs: passed (${audit.checkedFiles} files, ${audit.budgetRows.length} budgeted docs).`);
}
