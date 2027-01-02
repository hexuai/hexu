#!/usr/bin/env node
// Zero-dependency Manager <-> Core <-> UI parity & bundled-copy drift checker.
// Strictly read-only against repository files (never overwrites UI or Manager).
//
// Checks:
//   1. Executable parity cases against Manager's real TypeScript implementations
//      (plugins/manager/server/benchmarks.ts & statistics.ts) matching hexu-core
//      benchmark_rules and usage pricing tiers.
//   2. Cross-language constant parity against hexu-core Rust sources
//      (benchmark_rules.rs, tiers.rs) and UI Rust sources (benchmarks.rs, prices.rs).
//   3. Bundled Manager copy drift between hexu/plugins/manager and
//      <ui-dir>/bundled-plugins/manager with explicit, audited intended differences.

import {
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import * as nodeModule from "node:module";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const SCRIPT_PATH = fileURLToPath(import.meta.url);
const HEXU_ROOT = resolve(dirname(SCRIPT_PATH), "..");
const WORKSPACE_ROOT = resolve(HEXU_ROOT, "..");

const CORE_PARITY_RELATIVE_PATHS = Object.freeze([
  "server/benchmarks.ts",
  "server/benchmarks.test.ts",
  "server/statistics.ts",
  "server/statistics.test.ts",
]);

export const INTENDED_DIFFERENCES = Object.freeze([
  {
    id: "omit-gallery-assets",
    scope: "assets/**",
    description: "Gallery screenshots under assets/ live only in hexu and are omitted from bundled UI copies.",
  },
  {
    id: "strip-manifest-media",
    scope: "paseo-plugin.json",
    description: "Bundled UI copy strips the top-level \"media\" field referencing repo-only gallery screenshots.",
  },
  {
    id: "rewrite-readme-links",
    scope: "README.md",
    description: "Bundled UI copy strips assets/ image embeds and rewrites relative ../../ doc links to github.com/hexuai/hexu/blob/main/.",
  },
]);

const USAGE = [
  "Usage: node scripts/check-manager-parity.mjs [options]",
  "",
  "Verify Manager benchmark & pricing-tier parity with hexu-core and report",
  "bundled Manager copy drift against UI (strictly read-only; never overwrites UI).",
  "",
  "Options:",
  "  --ui-dir <path>        UI checkout containing bundled-plugins/manager",
  "                         (default: $HEXU_UI_DIR, ../.core-review/hexu-ui, or ../hexu-ui)",
  "  --core-dir <path>      hexu-core checkout (default: $HEXU_CORE_DIR or ../hexu-core)",
  "  --skip-drift           Skip bundled Manager copy drift check",
  "  --json                 Emit structured JSON report to stdout",
  "  --self-test            Run offline self-tests in temporary directories",
  "  -h, --help             Show this help message and exit",
].join("\n");

let hooksRegistered = false;

function ensureTsHooks(paseoRoot = join(WORKSPACE_ROOT, "hexu-paseo")) {
  if (hooksRegistered) return;
  hooksRegistered = true;
  const paseoPkg = join(paseoRoot, "package.json");
  const hasPaseo = existsSync(paseoPkg);
  if (typeof globalThis.Bun?.plugin === "function") {
    if (!hasPaseo) return;
    const req = nodeModule.createRequire(paseoPkg);
    globalThis.Bun.plugin({
      name: "resolve-local-paseo-deps",
      setup(build) {
        build.onResolve(
          { filter: /^(zod|@getpaseo\/plugin(?:\/.*)?|@getpaseo\/protocol(?:\/.*)?)$/ },
          (args) => ({ path: req.resolve(args.path) }),
        );
      },
    });
    return;
  }
  if (typeof nodeModule.registerHooks !== "function") return;
  const paseoParent = hasPaseo ? pathToFileURL(paseoPkg).href : null;
  nodeModule.registerHooks({
    resolve(specifier, context, nextResolve) {
      if ((specifier === "zod" || specifier.startsWith("@getpaseo/")) && paseoParent) {
        try {
          return nextResolve(specifier, context);
        } catch {
          return nextResolve(specifier, { ...context, parentURL: paseoParent });
        }
      }
      if (specifier.startsWith(".") && context.parentURL?.endsWith(".ts")) {
        try {
          return nextResolve(specifier, context);
        } catch {
          const candidate = new URL(`${specifier}.ts`, context.parentURL);
          if (existsSync(fileURLToPath(candidate))) {
            return { url: candidate.href, shortCircuit: true };
          }
          throw new Error(`Cannot resolve relative TypeScript module: ${specifier}`);
        }
      }
      return nextResolve(specifier, context);
    },
  });
}

function isDirectory(absPath) {
  try {
    return lstatSync(absPath).isDirectory();
  } catch {
    return false;
  }
}

function isRegularFile(absPath) {
  try {
    return lstatSync(absPath).isFile();
  } catch {
    return false;
  }
}

function listFilesRecursive(rootDir) {
  if (!isDirectory(rootDir)) return [];
  const out = [];
  const walk = (dir) => {
    const entries = readdirSync(dir, { withFileTypes: true });
    entries.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
    for (const entry of entries) {
      const full = join(dir, entry.name);
      if (entry.isDirectory()) {
        walk(full);
      } else if (entry.isFile()) {
        out.push(relative(rootDir, full).split(sep).join("/"));
      }
    }
  };
  walk(rootDir);
  return out;
}

function firstDiffLine(expected, actual) {
  const expLines = expected.split("\n");
  const actLines = actual.split("\n");
  const max = Math.max(expLines.length, actLines.length);
  for (let i = 0; i < max; i += 1) {
    if (expLines[i] !== actLines[i]) {
      return {
        line: i + 1,
        expected: expLines[i] ?? "<EOF>",
        actual: actLines[i] ?? "<EOF>",
        expectedLines: expLines.length,
        actualLines: actLines.length,
      };
    }
  }
  return null;
}

/**
 * Applies the explicit intended transform for a Manager file when copied into UI's
 * bundled-plugins/manager. Returns `{ omit, text, ruleId }`.
 */
export function transformForBundledUi(relPath, sourceText) {
  if (relPath.startsWith("assets/")) {
    return { omit: true, text: null, ruleId: "omit-gallery-assets" };
  }
  if (relPath === "paseo-plugin.json") {
    const transformed = sourceText.replace(/^ *"media": .*\n/m, "");
    return {
      omit: false,
      text: transformed,
      ruleId: transformed !== sourceText ? "strip-manifest-media" : null,
    };
  }
  if (relPath === "README.md") {
    const transformed = sourceText
      .replace(/!\[[^\]]*\]\(assets\/[^)]*\)\n\n?/g, "")
      .replaceAll("](../../", "](https://github.com/hexuai/hexu/blob/main/");
    return {
      omit: false,
      text: transformed,
      ruleId: transformed !== sourceText ? "rewrite-readme-links" : null,
    };
  }
  return { omit: false, text: sourceText, ruleId: null };
}

/**
 * Compares `sourceDir` (hexu/plugins/manager) against `targetDir`
 * (<ui-dir>/bundled-plugins/manager) strictly read-only, separating explicit
 * intended differences from real drift.
 */
export function checkBundledManagerDrift(sourceDir, targetDir) {
  if (!isDirectory(sourceDir)) {
    return {
      status: "fail",
      error: `Manager source directory not found: ${sourceDir}`,
      sourceDir,
      targetDir,
      sourceFileCount: 0,
      targetFileCount: 0,
      matchingFiles: 0,
      intendedDifferences: [],
      realDrift: [],
      coreParityFileDrift: [],
    };
  }
  if (!isDirectory(targetDir)) {
    return {
      status: "fail",
      error: `Bundled UI Manager directory not found: ${targetDir}`,
      sourceDir,
      targetDir,
      sourceFileCount: 0,
      targetFileCount: 0,
      matchingFiles: 0,
      intendedDifferences: [],
      realDrift: [],
      coreParityFileDrift: [],
    };
  }

  const sourceFiles = listFilesRecursive(sourceDir);
  const targetFiles = listFilesRecursive(targetDir);
  const targetSet = new Set(targetFiles);
  const expectedTargetFiles = new Set();

  const intendedDifferences = [];
  const realDrift = [];
  let matchingFiles = 0;

  for (const rel of sourceFiles) {
    if (rel.startsWith("assets/")) {
      if (targetSet.has(rel)) {
        realDrift.push({
          path: rel,
          kind: "unexpected-asset-in-ui",
          detail: "File under assets/ should be omitted from bundled UI copy (rule: omit-gallery-assets).",
        });
      } else {
        intendedDifferences.push({
          path: rel,
          ruleId: "omit-gallery-assets",
          detail: "Omitted from bundled UI copy as intended.",
        });
      }
      continue;
    }

    expectedTargetFiles.add(rel);
    const sourceText = readFileSync(join(sourceDir, rel), "utf8");
    const { text: expectedUiText, ruleId } = transformForBundledUi(rel, sourceText);

    if (!targetSet.has(rel)) {
      realDrift.push({
        path: rel,
        kind: "missing-in-ui",
        detail: "Present in hexu/plugins/manager but missing in bundled UI copy.",
      });
      continue;
    }

    const actualUiText = readFileSync(join(targetDir, rel), "utf8");
    if (actualUiText === expectedUiText) {
      matchingFiles += 1;
      if (ruleId) {
        intendedDifferences.push({
          path: rel,
          ruleId,
          detail: `Differs from hexu source solely by intended transform (${ruleId}).`,
        });
      }
    } else {
      const diff = firstDiffLine(expectedUiText, actualUiText);
      realDrift.push({
        path: rel,
        kind: "content-differs",
        intendedRuleApplied: ruleId,
        detail: ruleId
          ? `Differs from expected bundled copy even after applying intended transform (${ruleId}).`
          : "File contents differ between hexu/plugins/manager and bundled UI copy.",
        firstDiff: diff,
      });
    }
  }

  for (const rel of targetFiles) {
    if (!expectedTargetFiles.has(rel) && !rel.startsWith("assets/")) {
      realDrift.push({
        path: rel,
        kind: "only-in-ui",
        detail: "Present in bundled UI copy but absent from hexu/plugins/manager.",
      });
    }
  }

  intendedDifferences.sort((a, b) => a.path.localeCompare(b.path));
  realDrift.sort((a, b) => a.path.localeCompare(b.path));
  const coreSet = new Set(CORE_PARITY_RELATIVE_PATHS);
  const coreParityFileDrift = realDrift
    .filter((entry) => coreSet.has(entry.path))
    .map((entry) => entry.path);

  return {
    status: realDrift.length === 0 ? "pass" : "fail",
    error: null,
    sourceDir,
    targetDir,
    sourceFileCount: sourceFiles.length,
    targetFileCount: targetFiles.length,
    matchingFiles,
    intendedDifferences,
    realDrift,
    coreParityFileDrift,
  };
}

function parseRustNumber(raw) {
  const cleaned = raw.replaceAll("_", "").trim();
  const shift = cleaned.match(/^(\d+)\s*<<\s*(\d+)$/);
  if (shift) return Number(shift[1]) * (2 ** Number(shift[2]));
  const mul = cleaned.match(/^(\d+)\s*\*\s*(\d+)$/);
  if (mul) return Number(mul[1]) * Number(mul[2]);
  return Number(cleaned);
}

function extractRustConst(src, name) {
  const re = new RegExp(`pub const ${name}\\s*:[^=]+=\\s*([^;]+);`, "m");
  const m = src.match(re);
  return m ? m[1].trim() : null;
}

function extractRustStringArray(src, name) {
  const re = new RegExp(`(?:pub )?const ${name}\\s*:\\s*\\[&str;\\s*\\d+\\]\\s*=\\s*\\[([\\s\\S]*?)\\];`, "m");
  const m = src.match(re);
  if (!m) return null;
  return [...m[1].matchAll(/"([^"]+)"/g)].map((hit) => hit[1]);
}

function extractRustNumberArray(src, name) {
  const re = new RegExp(`pub const ${name}\\s*:\\s*\\[u64;\\s*\\d+\\]\\s*=\\s*\\[([\\s\\S]*?)\\];`, "m");
  const m = src.match(re);
  if (!m) return null;
  return [...m[1].matchAll(/[0-9][0-9_]*/g)].map((hit) => Number(hit[0].replaceAll("_", "")));
}

function extractRustPairArray(src, name) {
  const re = new RegExp(`pub const ${name}\\s*:\\s*\\[\\(&str,\\s*&str\\);\\s*\\d+\\]\\s*=\\s*\\[([\\s\\S]*?)\\];`, "m");
  const m = src.match(re);
  if (!m) return null;
  const resolveToken = (tok) => {
    const trimmed = tok.trim();
    if (trimmed.startsWith('"') && trimmed.endsWith('"')) return trimmed.slice(1, -1);
    const val = extractRustConst(src, trimmed);
    return val ? val.replace(/^"|"$/g, "") : trimmed;
  };
  return [...m[1].matchAll(/\(\s*([^,]+?)\s*,\s*([^)]+?)\s*\)/g)].map((hit) => [
    resolveToken(hit[1]),
    resolveToken(hit[2]),
  ]);
}

export function checkCoreConstantsParity({ coreDir, uiDir, benchmarksMod, statisticsMod }) {
  const checks = [];
  const failures = [];
  const assertEq = (id, actual, expected) => {
    const actualJson = JSON.stringify(actual);
    const expectedJson = JSON.stringify(expected);
    const ok = actualJson === expectedJson;
    checks.push({ id, ok, actual, expected });
    if (!ok) {
      failures.push(`${id}: manager=${actualJson} core/ui=${expectedJson}`);
    }
  };

  const benchRulesPath = join(coreDir, "crates/hexu-model-api/src/benchmark_rules.rs");
  if (!isRegularFile(benchRulesPath)) {
    failures.push(`Missing Core benchmark_rules.rs at ${benchRulesPath}`);
  } else {
    const rust = readFileSync(benchRulesPath, "utf8");
    assertEq("benchmark.CACHE_VERSION", benchmarksMod.CACHE_VERSION, parseRustNumber(extractRustConst(rust, "CACHE_VERSION") ?? "NaN"));
    assertEq("benchmark.BENCHMARKS_FILE", benchmarksMod.BENCHMARKS_FILE, (extractRustConst(rust, "BENCHMARKS_FILE") ?? "").replace(/^"|"$/g, ""));
    assertEq("benchmark.MODELS_DEV_URL", benchmarksMod.MODELS_DEV_URL, (extractRustConst(rust, "MODELS_DEV_URL") ?? "").replace(/^"|"$/g, ""));
    assertEq("benchmark.MAX_DOWNLOAD_BYTES", benchmarksMod.MAX_DOWNLOAD_BYTES, parseRustNumber(extractRustConst(rust, "MAX_DOWNLOAD_BYTES") ?? "NaN"));
    assertEq("benchmark.MAX_AGE_DAYS", benchmarksMod.MAX_AGE_DAYS, parseRustNumber(extractRustConst(rust, "MAX_AGE_DAYS") ?? "NaN"));
    const retrySecs = parseRustNumber(extractRustConst(rust, "RETRY_COOLDOWN_SECS") ?? "NaN");
    assertEq("benchmark.RETRY_COOLDOWN_MS", benchmarksMod.RETRY_COOLDOWN_MS, retrySecs * 1000);
    const coreAliases = Object.fromEntries(extractRustPairArray(rust, "MODEL_ALIASES") ?? []);
    assertEq("benchmark.MODEL_ALIASES", benchmarksMod.MODEL_ALIASES, coreAliases);
    assertEq("benchmark.BENCHMARK_NAME_ALIASES", benchmarksMod.BENCHMARK_NAME_ALIASES, extractRustPairArray(rust, "BENCHMARK_NAME_ALIASES"));
    const corePriorities = {
      artificial_analysis_api: parseRustNumber(extractRustConst(rust, "PRIORITY_ARTIFICIAL_ANALYSIS_API") ?? "NaN"),
      artificial_analysis_public: parseRustNumber(extractRustConst(rust, "PRIORITY_ARTIFICIAL_ANALYSIS_PUBLIC") ?? "NaN"),
      models_dev: parseRustNumber(extractRustConst(rust, "PRIORITY_MODELS_DEV") ?? "NaN"),
      builtin: parseRustNumber(extractRustConst(rust, "PRIORITY_BUILTIN") ?? "NaN"),
      unknown: parseRustNumber(extractRustConst(rust, "PRIORITY_UNKNOWN") ?? "NaN"),
    };
    assertEq("benchmark.SOURCE_PRIORITY", benchmarksMod.SOURCE_PRIORITY, corePriorities);
  }

  const tiersPath = join(coreDir, "crates/hexu-usage-api/src/tiers.rs");
  if (!isRegularFile(tiersPath)) {
    failures.push(`Missing Core tiers.rs at ${tiersPath}`);
  } else {
    const rust = readFileSync(tiersPath, "utf8");
    assertEq("pricing.PRICE_STEPS", [...statisticsMod.PRICE_STEPS], extractRustNumberArray(rust, "PROMPT_TIER_THRESHOLDS"));
    assertEq("pricing.HOUR_CACHE_MULT", statisticsMod.HOUR_CACHE_MULT, parseRustNumber(extractRustConst(rust, "ANTHROPIC_HOUR_CACHE_MULTIPLIER") ?? "NaN"));
    assertEq("pricing.US_ONLY_MULT", statisticsMod.US_ONLY_MULT, parseRustNumber(extractRustConst(rust, "ANTHROPIC_US_ONLY_MULTIPLIER") ?? "NaN"));
    assertEq("pricing.SEARCH_USD", statisticsMod.SEARCH_USD, parseRustNumber(extractRustConst(rust, "ANTHROPIC_SEARCH_USD") ?? "NaN"));
  }

  if (uiDir) {
    const uiBenchPath = join(uiDir, "src/benchmarks.rs");
    if (isRegularFile(uiBenchPath)) {
      const uiBench = readFileSync(uiBenchPath, "utf8");
      assertEq("ui.benchmarks_uses_core_rules", uiBench.includes("hexu_model_api::benchmark_rules"), true);
    }
    const uiPricesPath = join(uiDir, "src/statistics/prices.rs");
    if (isRegularFile(uiPricesPath)) {
      const uiPrices = readFileSync(uiPricesPath, "utf8");
      assertEq("ui.prices_uses_core_tiers", uiPrices.includes("hexu_usage_api::tiers"), true);
      assertEq("pricing.PRICE_MAKERS_vs_ui", [...statisticsMod.PRICE_MAKERS], extractRustStringArray(uiPrices, "MAKERS"));
      assertEq("pricing.PRICE_RESELLERS_vs_ui", [...statisticsMod.PRICE_RESELLERS], extractRustStringArray(uiPrices, "RESELLERS"));
    }
  }

  return {
    status: failures.length === 0 ? "pass" : "fail",
    checksRun: checks.length,
    failures,
  };
}

export function runExecutableParityCases(benchmarksMod, statisticsMod) {
  const cases = [];

  const runCase = (id, area, fn) => {
    let assertions = 0;
    const eq = (actual, expected, label) => {
      assertions += 1;
      const a = JSON.stringify(actual);
      const e = JSON.stringify(expected);
      if (a !== e) {
        throw new Error(`${label}: got ${a}, expected ${e}`);
      }
    };
    const is = (actual, expected, label) => {
      assertions += 1;
      if (!Object.is(actual, expected)) {
        throw new Error(`${label}: got ${String(actual)}, expected ${String(expected)}`);
      }
    };
    try {
      fn({ eq, is });
      cases.push({ id, area, status: "pass", assertions, error: null });
    } catch (err) {
      cases.push({
        id,
        area,
        status: "fail",
        assertions,
        error: err instanceof Error ? err.message : String(err),
      });
    }
  };

  // --- Benchmark executable parity cases ---
  runCase("benchmark.suffix_and_alias", "benchmarks", ({ eq }) => {
    eq(benchmarksMod.withoutModelSuffix("claude-opus-4-5-20251101"), "claude-opus-4-5", "dash date suffix");
    eq(benchmarksMod.withoutModelSuffix("model@20251101"), "model", "at date suffix");
    eq(benchmarksMod.withoutModelSuffix("gemini-4-helium[1m]"), "gemini-4-helium", "bracket suffix");
    eq(benchmarksMod.withoutModelSuffix("gemini-4-helium[1m]-20251101"), "gemini-4-helium", "bracket before date");
    eq(benchmarksMod.withoutModelSuffix("model-2025110"), "model-2025110", "7-digit kept");
    eq(benchmarksMod.withoutModelSuffix("model-202511011"), "model-202511011", "9-digit kept");
    eq(benchmarksMod.withoutModelSuffix("-20251101"), "-20251101", "empty stem dash kept");
    eq(benchmarksMod.withoutModelSuffix("@20251101"), "@20251101", "empty stem at kept");

    eq(benchmarksMod.resolveModelAlias("gemini-4-helium"), "gemini-helium", "alias");
    eq(benchmarksMod.resolveModelAlias("toString"), "toString", "prototype safety");
    eq(benchmarksMod.normalizeModelKey("  google/Gemini_4.Helium[1m]  "), "gemini-helium", "normalized alias");
    eq(benchmarksMod.normalizeModelKey("openai/gpt-6.3_astra"), "gpt-6-3-astra", "normalized punctuation");
    eq(benchmarksMod.normalizeModelKey("   "), "", "empty key");
  });

  runCase("benchmark.canonicalize_and_effort", "benchmarks", ({ eq }) => {
    eq(benchmarksMod.canonicalizeBenchmark("Terminal-Bench 4.1"), { name: "Terminal-Bench", version: "4.1" }, "embedded version");
    eq(benchmarksMod.canonicalizeBenchmark("Terminal Bench v4.1"), { name: "Terminal-Bench", version: "4.1" }, "alias + v prefix");
    eq(benchmarksMod.canonicalizeBenchmark("Terminal-Bench 4.1", "4.0"), { name: "Terminal-Bench 4.1", version: null }, "conflicting versions never merged");
    eq(benchmarksMod.canonicalizeBenchmark("Terminal-Bench Science 1.0"), { name: "Terminal-Bench-Science", version: "1.0" }, "science alias");
    eq(benchmarksMod.canonicalizeBenchmark("GDPval-AA", "v2"), { name: "GDPval-AA", version: "2" }, "gdpval v2");
    eq(benchmarksMod.canonicalizeBenchmark("  Custom   Bench  ", "V3.2"), { name: "Custom Bench", version: "3.2" }, "whitespace collapse + V prefix");
    eq(benchmarksMod.canonicalizeBenchmark("Custom", "vnext"), { name: "Custom", version: "vnext" }, "non-numeric v preserved");

    eq(benchmarksMod.extractEffort("max effort"), "max", "max effort");
    eq(benchmarksMod.extractEffort("Extra High"), "xhigh", "extra high");
    eq(benchmarksMod.extractEffort("codex (extra-high effort)"), "xhigh", "paren extra-high effort");
    eq(benchmarksMod.extractEffort("reasoning_high"), "high", "underscore suffix");
    eq(benchmarksMod.extractEffort("none"), "none", "none");
    eq(benchmarksMod.extractEffort("off"), "off", "off");
    eq(benchmarksMod.extractEffort("reasoning_none"), null, "underscore none excluded");
    eq(benchmarksMod.extractEffort(""), null, "empty effort");
  });

  runCase("benchmark.source_priority", "benchmarks", ({ eq }) => {
    const ordered = [
      "unknown",
      "builtin",
      "models_dev",
      "artificial_analysis_public",
      "artificial_analysis_api",
    ];
    ordered.forEach((kind, rank) => {
      eq(benchmarksMod.sourcePriority(kind), rank, `rank ${kind}`);
    });
    eq(benchmarksMod.sourcePriority("future_source"), 0, "unknown fails closed");
    eq(benchmarksMod.sourcePriority("constructor"), 0, "prototype key fails closed");
    eq(
      benchmarksMod.compareBenchmarkObservations(
        { sourceKind: "models_dev", score: 10 },
        { sourceKind: "builtin", score: 99 },
      ) > 0,
      true,
      "higher source priority beats higher score",
    );
    eq(
      benchmarksMod.compareBenchmarkObservations(
        { sourceKind: "models_dev", score: 62.5 },
        { sourceKind: "models_dev", score: 40 },
      ) > 0,
      true,
      "same priority breaks tie by higher score",
    );
  });

  runCase("benchmark.dates_staleness_and_cooldown", "benchmarks", ({ eq }) => {
    eq(benchmarksMod.parseIsoDateDays("1970-01-01"), 0, "epoch");
    eq(benchmarksMod.parseIsoDateDays("1969-12-31"), -1, "pre-epoch");
    eq(benchmarksMod.isValidIsoDate("2024-02-29"), true, "leap 2024");
    eq(benchmarksMod.isValidIsoDate("2000-02-29"), true, "leap 2000");
    for (const bad of ["", "soon", "2026-02-29", "1900-02-29", "2100-02-29", "2030-04-31", "2030-13-01", "2030-01-10T00:00:00Z"]) {
      eq(benchmarksMod.isValidIsoDate(bad), false, `invalid date ${bad}`);
    }

    const startMs = Date.parse("2030-01-10T00:00:00Z");
    const endMs = startMs + 86_400_000 - 1;
    for (const nowMs of [startMs, endMs]) {
      eq(benchmarksMod.isCacheStale("2030-01-10", nowMs), false, "same day fresh");
      eq(benchmarksMod.isCacheStale("2030-01-04", nowMs), false, "6 days fresh");
      eq(benchmarksMod.isCacheStale("2030-01-03", nowMs), true, "7 days stale");
      eq(benchmarksMod.isCacheStale("2030-02-01", nowMs), false, "future fresh");
      eq(benchmarksMod.isCacheStale("2026-02-29", nowMs), true, "invalid leap day stale");
    }

    eq(benchmarksMod.isRefreshDue("2030-01-01", startMs - 1, startMs), false, "clock skew fails closed");
    eq(benchmarksMod.isRefreshDue("2030-01-01", startMs + benchmarksMod.RETRY_COOLDOWN_MS - 1, startMs), false, "within cooldown");
    eq(benchmarksMod.isRefreshDue("2030-01-01", startMs + benchmarksMod.RETRY_COOLDOWN_MS, startMs), true, "cooldown elapsed");
  });

  // --- Pricing tier executable parity cases ---
  runCase("pricing.size_class_boundaries", "pricing", ({ eq }) => {
    const steps = [...statisticsMod.PRICE_STEPS];
    eq(statisticsMod.sizeClass(0), 0, "sizeClass(0)");
    eq(statisticsMod.thresholdForSizeClass(0), null, "threshold(0)");
    steps.forEach((step, idx) => {
      eq(statisticsMod.sizeClass(step - 1), idx, `below ${step}`);
      eq(statisticsMod.sizeClass(step), idx, `at ${step}`);
      eq(statisticsMod.sizeClass(step + 1), idx + 1, `above ${step}`);
      eq(statisticsMod.thresholdForSizeClass(idx + 1), step, `threshold ${idx + 1}`);
    });
    eq(statisticsMod.sizeClass(Number.MAX_SAFE_INTEGER), steps.length, "max safe int");
    eq(statisticsMod.thresholdForSizeClass(steps.length + 1), null, "out of range high");
    eq(statisticsMod.thresholdForSizeClass(255), null, "u8 max out of range");
  });

  runCase("pricing.tier_selection", "pricing", ({ eq }) => {
    const base = { input: 0.1, output: 0.5 };
    const t100 = { input: 0.5, output: 2.5 };
    const t200 = { input: 1.0, output: 5.0, cache_read: 0.1, cache_write: 1.25 };
    const unsorted = [
      { size: 200_000, rates: t200 },
      { size: 100_000, rates: t100 },
    ];
    eq(statisticsMod.selectTierRates(base, unsorted, statisticsMod.sizeClass(0)), base, "0 -> base");
    eq(statisticsMod.selectTierRates(base, unsorted, statisticsMod.sizeClass(100_000)), base, "100k -> base");
    eq(statisticsMod.selectTierRates(base, unsorted, statisticsMod.sizeClass(100_001)), t100, "100k+1 -> t100");
    eq(statisticsMod.selectTierRates(base, unsorted, statisticsMod.sizeClass(200_000)), t100, "200k -> t100");
    eq(statisticsMod.selectTierRates(base, unsorted, statisticsMod.sizeClass(200_001)), t200, "200k+1 -> t200");
    eq(statisticsMod.selectTierRates(base, unsorted, 8), base, "unknown sizeClass 8 -> base");
    eq(statisticsMod.selectTierRates(base, unsorted, 255), base, "unknown sizeClass 255 -> base");

    const dup = [
      { size: 100_000, rates: base },
      { size: 100_000, rates: t100 },
    ];
    eq(statisticsMod.selectTierRates(base, dup, statisticsMod.sizeClass(100_001)), t100, "duplicate tie -> later");
  });

  runCase("pricing.anthropic_and_non_anthropic", "pricing", ({ eq }) => {
    const empty = {
      input: 0,
      cacheRead: 0,
      cacheWrite: 0,
      cacheWriteHour: 0,
      output: 0,
      searches: 0,
      reported: 0,
      requests: 1,
      sizeClass: 0,
      usOnly: false,
    };
    const opus = {
      base: { input: 5.0, output: 25.0, cache_read: 0.5, cache_write: 6.25 },
      tiers: [],
      isAnthropic: true,
    };
    const opusRow = {
      ...empty,
      input: 1_000_000,
      cacheRead: 1_000_000,
      cacheWrite: 1_000_000,
      cacheWriteHour: 1_000_000,
      output: 1_000_000,
      searches: 100,
      requests: 10,
      usOnly: true,
    };
    const us = statisticsMod.priceRow(opus, opusRow);
    eq(us.status, "priced", "opus us status");
    eq(statisticsMod.roundUsd(us.totalUsd), 52.425, "opus us total");
    eq(statisticsMod.roundUsd(us.savedUsd), -1.925, "opus us saved");

    const global = statisticsMod.priceRow(opus, { ...opusRow, usOnly: false });
    eq(statisticsMod.roundUsd(global.totalUsd), 47.75, "opus global total");
    eq(statisticsMod.roundUsd(global.savedUsd), -1.75, "opus global saved");

    const nonAnthropic = {
      base: { input: 2.0, output: 4.0, cache_write: 3.0 },
      tiers: [],
      isAnthropic: false,
    };
    const na = statisticsMod.priceRow(nonAnthropic, { ...opusRow, searches: 50, usOnly: true });
    eq(statisticsMod.roundUsd(na.totalUsd), 14.0, "non-anthropic total");
    eq(statisticsMod.roundUsd(na.savedUsd), -2.0, "non-anthropic saved");

    const haiku = {
      base: { input: 0.1, output: 0.5 },
      tiers: [{ size: 100_000, rates: { input: 0.5, output: 2.5 } }],
      isAnthropic: true,
    };
    const hUsage = { ...empty, input: 1_000_000, output: 1_000_000, requests: 2 };
    eq(statisticsMod.roundUsd(statisticsMod.priceRow(haiku, { ...hUsage, sizeClass: statisticsMod.sizeClass(100_000) }).totalUsd), 0.6, "haiku base");
    eq(statisticsMod.roundUsd(statisticsMod.priceRow(haiku, { ...hUsage, sizeClass: statisticsMod.sizeClass(100_001) }).totalUsd), 3.0, "haiku tier");
  });

  runCase("pricing.free_fallback_and_invalid_rates", "pricing", ({ eq }) => {
    const empty = {
      input: 10_000,
      cacheRead: 0,
      cacheWrite: 0,
      cacheWriteHour: 0,
      output: 5_000,
      searches: 0,
      reported: 0,
      requests: 7,
      sizeClass: 0,
      usOnly: false,
    };
    const free = { base: { input: 0, output: 0 }, tiers: [], isAnthropic: false };
    eq(statisticsMod.priceRow(free, empty), { status: "priced", totalUsd: 0, savedUsd: 0, unpricedRequests: 0 }, "free model priced");
    eq(statisticsMod.priceRow(null, { ...empty, reported: 2_500_000 }), { status: "reported_fallback", totalUsd: 2.5, savedUsd: 0, unpricedRequests: 0 }, "reported fallback");
    eq(statisticsMod.priceRow(null, empty), { status: "unpriced", totalUsd: 0, savedUsd: 0, unpricedRequests: 7 }, "unpriced");
    eq(statisticsMod.isCostUnavailable(7, 0, 0), true, "cost unavailable");
    eq(statisticsMod.isCostUnavailable(7, 1, 0), false, "partial priced");
    eq(statisticsMod.isCostUnavailable(0, 0, 1), false, "reported fallback available");

    for (const bad of [
      { input: -1, output: 1 },
      { input: Number.NaN, output: 1 },
      { input: 1, output: 1, cache_read: Number.POSITIVE_INFINITY },
    ]) {
      const badModel = { base: bad, tiers: [], isAnthropic: false };
      eq(statisticsMod.computeRowDollars(badModel, empty), null, "invalid rate rejected");
      eq(statisticsMod.priceRow(badModel, { ...empty, reported: 2_500_000 }).status, "reported_fallback", "invalid rate falls back to reported");
      eq(statisticsMod.priceRow(badModel, empty).status, "unpriced", "invalid rate fails closed to unpriced");
    }
  });

  runCase("pricing.microdollar_rounding", "pricing", ({ eq, is }) => {
    eq(statisticsMod.roundUsd(0.1 + 0.2), 0.3, "0.1 + 0.2");
    eq(statisticsMod.roundUsd(0.000_000_5), 0.000_001, "+0.5u -> +1u");
    eq(statisticsMod.roundUsd(0.000_001_5), 0.000_002, "+1.5u -> +2u");
    is(statisticsMod.roundUsd(-0.000_000_5), 0, "-0.5u -> +0 (not -0)");
    is(statisticsMod.roundUsd(-0), 0, "-0 -> +0");
    eq(statisticsMod.roundUsd(-0.000_001_5), -0.000_001, "-1.5u -> -1u");
    eq(statisticsMod.roundUsd(-0.000_001_6), -0.000_002, "-1.6u -> -2u");
  });

  const failed = cases.filter((c) => c.status !== "pass");
  return {
    status: failed.length === 0 ? "pass" : "fail",
    totalCases: cases.length,
    passedCases: cases.length - failed.length,
    failedCases: failed.length,
    totalAssertions: cases.reduce((sum, c) => sum + c.assertions, 0),
    cases,
  };
}

function resolveDefaultUiDir() {
  if (process.env.HEXU_UI_DIR) return resolve(process.env.HEXU_UI_DIR);
  const coreReviewUi = join(WORKSPACE_ROOT, ".core-review/hexu-ui");
  if (isDirectory(join(coreReviewUi, "bundled-plugins/manager"))) return coreReviewUi;
  const siblingUi = join(WORKSPACE_ROOT, "hexu-ui");
  if (isDirectory(join(siblingUi, "bundled-plugins/manager"))) return siblingUi;
  return coreReviewUi;
}

function resolveDefaultCoreDir() {
  if (process.env.HEXU_CORE_DIR) return resolve(process.env.HEXU_CORE_DIR);
  return join(WORKSPACE_ROOT, "hexu-core");
}

function runSelfTest() {
  const results = [];
  const assert = (cond, msg) => {
    if (!cond) throw new Error(msg);
  };
  const run = async (name, fn) => {
    try {
      await fn();
      results.push({ name, ok: true, error: null });
    } catch (err) {
      results.push({ name, ok: false, error: err instanceof Error ? err.message : String(err) });
    }
  };

  return (async () => {
    const tmp = mkdtempSync(join(tmpdir(), "check-manager-parity-selftest-"));
    try {
      await run("intended differences pass with zero real drift", () => {
        const src = join(tmp, "ok-src");
        const dst = join(tmp, "ok-dst");
        mkdirSync(join(src, "assets"), { recursive: true });
        mkdirSync(join(src, "server"), { recursive: true });
        mkdirSync(join(dst, "server"), { recursive: true });

        writeFileSync(join(src, "assets/shot.png"), "png");
        writeFileSync(
          join(src, "paseo-plugin.json"),
          '{\n  "id": "manager",\n  "media": ["assets/shot.png"],\n  "name": "Manager"\n}\n',
        );
        writeFileSync(
          join(dst, "paseo-plugin.json"),
          '{\n  "id": "manager",\n  "name": "Manager"\n}\n',
        );
        writeFileSync(
          join(src, "README.md"),
          "# Manager\n\n![Shot](assets/shot.png)\n\nSee [Guide](../../docs/guide.md).\n",
        );
        writeFileSync(
          join(dst, "README.md"),
          "# Manager\n\nSee [Guide](https://github.com/hexuai/hexu/blob/main/docs/guide.md).\n",
        );
        writeFileSync(join(src, "server/benchmarks.ts"), "export const X = 1;\n");
        writeFileSync(join(dst, "server/benchmarks.ts"), "export const X = 1;\n");

        const report = checkBundledManagerDrift(src, dst);
        assert(report.status === "pass", `expected pass, got ${JSON.stringify(report)}`);
        assert(report.realDrift.length === 0, "expected 0 realDrift");
        assert(report.intendedDifferences.length === 3, `expected 3 intended differences, got ${report.intendedDifferences.length}`);
      });

      await run("real drift beyond intended transforms is detected", () => {
        const src = join(tmp, "bad-src");
        const dst = join(tmp, "bad-dst");
        mkdirSync(join(src, "assets"), { recursive: true });
        mkdirSync(join(src, "server"), { recursive: true });
        mkdirSync(join(dst, "assets"), { recursive: true });
        mkdirSync(join(dst, "server"), { recursive: true });

        writeFileSync(join(src, "assets/shot.png"), "png");
        writeFileSync(join(dst, "assets/shot.png"), "png");
        writeFileSync(join(src, "README.md"), "# Manager\n\nSee [Guide](../../docs/guide.md).\n");
        writeFileSync(join(dst, "README.md"), "# Manager UI Drift\n\nSee [Guide](https://github.com/hexuai/hexu/blob/main/docs/guide.md).\n");
        writeFileSync(join(src, "server/statistics.ts"), "export const A = 1;\n");
        writeFileSync(join(dst, "server/statistics.ts"), "export const A = 2;\n");
        writeFileSync(join(src, "server/only-src.ts"), "1\n");
        writeFileSync(join(dst, "server/only-ui.ts"), "2\n");

        const report = checkBundledManagerDrift(src, dst);
        assert(report.status === "fail", "expected fail");
        const kinds = new Map(report.realDrift.map((d) => [d.path, d.kind]));
        assert(kinds.get("assets/shot.png") === "unexpected-asset-in-ui", "unexpected asset");
        assert(kinds.get("README.md") === "content-differs", "readme extra drift");
        assert(kinds.get("server/statistics.ts") === "content-differs", "statistics drift");
        assert(kinds.get("server/only-src.ts") === "missing-in-ui", "missing in ui");
        assert(kinds.get("server/only-ui.ts") === "only-in-ui", "only in ui");
        assert(report.coreParityFileDrift.includes("server/statistics.ts"), "core parity file flagged");
      });

      await run("executable parity passes on live Manager modules and catches planted fault", async () => {
        ensureTsHooks();
        const benchMod = await import(pathToFileURL(join(HEXU_ROOT, "plugins/manager/server/benchmarks.ts")).href);
        const statsMod = await import(pathToFileURL(join(HEXU_ROOT, "plugins/manager/server/statistics.ts")).href);
        const passReport = runExecutableParityCases(benchMod, statsMod);
        assert(passReport.status === "pass", `expected pass, got ${JSON.stringify(passReport)}`);

        const brokenStats = { ...statsMod, sizeClass: () => 0 };
        const failReport = runExecutableParityCases(benchMod, brokenStats);
        assert(failReport.status === "fail", "expected planted sizeClass fault to fail");
      });

      await run("core constant parser detects planted constant mismatch", async () => {
        ensureTsHooks();
        const benchMod = await import(pathToFileURL(join(HEXU_ROOT, "plugins/manager/server/benchmarks.ts")).href);
        const statsMod = await import(pathToFileURL(join(HEXU_ROOT, "plugins/manager/server/statistics.ts")).href);
        const fakeCore = join(tmp, "fake-core");
        mkdirSync(join(fakeCore, "crates/hexu-model-api/src"), { recursive: true });
        mkdirSync(join(fakeCore, "crates/hexu-usage-api/src"), { recursive: true });
        const realCore = resolveDefaultCoreDir();
        const realBench = readFileSync(join(realCore, "crates/hexu-model-api/src/benchmark_rules.rs"), "utf8");
        const realTiers = readFileSync(join(realCore, "crates/hexu-usage-api/src/tiers.rs"), "utf8");
        writeFileSync(
          join(fakeCore, "crates/hexu-model-api/src/benchmark_rules.rs"),
          realBench.replace("pub const MAX_AGE_DAYS: i32 = 7;", "pub const MAX_AGE_DAYS: i32 = 14;"),
        );
        writeFileSync(join(fakeCore, "crates/hexu-usage-api/src/tiers.rs"), realTiers);
        const res = checkCoreConstantsParity({
          coreDir: fakeCore,
          uiDir: null,
          benchmarksMod: benchMod,
          statisticsMod: statsMod,
        });
        assert(res.status === "fail", "expected tampered MAX_AGE_DAYS to fail");
        assert(res.failures.some((f) => f.includes("MAX_AGE_DAYS")), "expected MAX_AGE_DAYS failure");
      });
    } finally {
      rmSync(tmp, { recursive: true, force: true });
    }
    return {
      ok: results.every((r) => r.ok),
      results,
    };
  })();
}

function parseArgs(argv) {
  const opts = {
    uiDir: null,
    coreDir: null,
    skipDrift: false,
    json: false,
    selfTest: false,
    help: false,
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "-h" || arg === "--help") opts.help = true;
    else if (arg === "--json") opts.json = true;
    else if (arg === "--self-test") opts.selfTest = true;
    else if (arg === "--skip-drift") opts.skipDrift = true;
    else if (arg === "--ui-dir" && i + 1 < argv.length) opts.uiDir = resolve(argv[++i]);
    else if (arg === "--core-dir" && i + 1 < argv.length) opts.coreDir = resolve(argv[++i]);
    else throw new Error(`Unknown or incomplete option: ${arg}`);
  }
  return opts;
}

function printHumanReport(report) {
  console.log("Manager Parity & Drift Report");
  console.log(`  Source: ${report.sourceDir}`);
  console.log(`  Core:   ${report.coreDir}`);
  if (report.uiDir) console.log(`  UI:     ${report.uiDir}`);
  console.log("");

  console.log(`[${report.executableParity.status.toUpperCase()}] Executable parity (${report.executableParity.passedCases}/${report.executableParity.totalCases} cases, ${report.executableParity.totalAssertions} assertions)`);
  for (const c of report.executableParity.cases) {
    const tag = c.status === "pass" ? "PASS" : "FAIL";
    console.log(`  - ${tag} ${c.id} (${c.assertions} assertions)${c.error ? `: ${c.error}` : ""}`);
  }

  console.log(`[${report.coreConstants.status.toUpperCase()}] Core/UI constant parity (${report.coreConstants.checksRun} checks)`);
  for (const f of report.coreConstants.failures) {
    console.log(`  - FAIL ${f}`);
  }

  if (report.drift) {
    console.log(
      `[${report.drift.status.toUpperCase()}] Bundled Manager copy drift (${report.drift.matchingFiles} matching, ${report.drift.intendedDifferences.length} intended differences, ${report.drift.realDrift.length} real drift)`,
    );
    if (report.drift.error) {
      console.log(`  - ERROR ${report.drift.error}`);
    }
    if (report.drift.intendedDifferences.length > 0) {
      console.log("  Explicit intended differences:");
      for (const item of report.drift.intendedDifferences) {
        console.log(`    * ${item.path} [${item.ruleId}]: ${item.detail}`);
      }
    }
    if (report.drift.realDrift.length > 0) {
      console.log("  Real drift (UI not overwritten):");
      for (const item of report.drift.realDrift) {
        const loc = item.firstDiff ? ` (line ${item.firstDiff.line})` : "";
        console.log(`    ! ${item.path} [${item.kind}]${loc}: ${item.detail}`);
      }
    }
  }
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.help) {
    console.log(USAGE);
    return;
  }
  if (opts.selfTest) {
    const res = await runSelfTest();
    if (opts.json) {
      console.log(JSON.stringify(res, null, 2));
    } else {
      for (const item of res.results) {
        console.log(`${item.ok ? "PASS" : "FAIL"} ${item.name}${item.error ? `: ${item.error}` : ""}`);
      }
    }
    if (!res.ok) process.exit(1);
    return;
  }

  ensureTsHooks();
  const sourceDir = join(HEXU_ROOT, "plugins/manager");
  const coreDir = opts.coreDir ?? resolveDefaultCoreDir();
  const uiDir = opts.uiDir ?? resolveDefaultUiDir();

  const benchmarksMod = await import(pathToFileURL(join(sourceDir, "server/benchmarks.ts")).href);
  const statisticsMod = await import(pathToFileURL(join(sourceDir, "server/statistics.ts")).href);

  const executableParity = runExecutableParityCases(benchmarksMod, statisticsMod);
  const coreConstants = checkCoreConstantsParity({
    coreDir,
    uiDir: isDirectory(uiDir) ? uiDir : null,
    benchmarksMod,
    statisticsMod,
  });
  const drift = opts.skipDrift
    ? null
    : checkBundledManagerDrift(sourceDir, join(uiDir, "bundled-plugins/manager"));

  const ok =
    executableParity.status === "pass" &&
    coreConstants.status === "pass" &&
    (drift === null || drift.status === "pass");

  const report = {
    ok,
    readOnly: true,
    sourceDir,
    coreDir,
    uiDir: opts.skipDrift ? null : uiDir,
    intendedDifferenceRules: INTENDED_DIFFERENCES,
    executableParity,
    coreConstants,
    drift,
  };

  if (opts.json) {
    console.log(JSON.stringify(report, null, 2));
  } else {
    printHumanReport(report);
  }
  if (!ok) process.exit(1);
}

if (process.argv[1] && resolve(process.argv[1]) === SCRIPT_PATH) {
  main().catch((err) => {
    console.error(err instanceof Error ? err.message : String(err));
    process.exit(1);
  });
}
