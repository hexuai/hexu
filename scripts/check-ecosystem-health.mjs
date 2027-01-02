#!/usr/bin/env node
// Zero-dependency multi-repo ecosystem health runner for `hexu`.
// Orchestrates cross-repo plugin, skill-parity, community registry, umbrella & core docs,
// and manifest schema checks in one command with structured pass/skip/fail/duration reporting.

import { spawnSync } from "node:child_process";
import {
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT_PATH = fileURLToPath(import.meta.url);
const HEXU_ROOT = fileURLToPath(new URL("../", import.meta.url));
const MAX_BUFFER_BYTES = 16 * 1024 * 1024;
const MANIFEST_SCAN_MAX_DEPTH = 3;

const SIBLING_MANIFEST_TREES = Object.freeze([
  "plugins",
  "examples/plugins",
  "../hexu-paseo/plugins",
  "../hexu-paseo/plugin-examples",
  "../hexu-plugins/plugins",
  "../hexu-ui/bundled-plugins",
]);

const MANIFEST_FILENAMES = new Set(["hexu-plugin.json", "paseo-plugin.json"]);
const SKIP_SCAN_DIRS = new Set(["node_modules", "target", "dist"]);

const USAGE = [
  "Usage: node scripts/check-ecosystem-health.mjs [options]",
  "",
  "Run cross-repo Hexu ecosystem plugin, skill-parity, registry, and umbrella/core docs checks",
  "with pass/skip/fail/duration reporting. Sibling repos that are not checked out",
  "alongside hexu/ are skipped gracefully.",
  "",
  "Checks:",
  "  umbrella-plugins       node scripts/check-plugin-ecosystem.mjs [--self-test]",
  "  umbrella-docs          node scripts/check-docs-links.mjs [--self-test]",
  "  paseo-plugins          node ../hexu-paseo/scripts/check-paseo-plugins.mjs [--self-test]",
  "  community-registry     node ../hexu-plugins/scripts/check-registry.mjs [--self-test]",
  "  core-docs              node ../hexu-core/scripts/docs.mjs check | --self-test",
  "  core-plugin-manifests  node ../hexu-core/scripts/check-plugin-manifests.mjs --self-test [+ sibling trees]",
  "",
  "Options:",
  "  --list                 Print selected checks and commands without running",
  "  --json                 Emit structured JSON report to stdout",
  "  --self-test            Run built-in unit self-tests for this runner (offline, temp dirs)",
  "  --self-tests           Run --self-test suites across checks that support it",
  "  --full-manifests       Validate all discovered sibling plugin trees in core-plugin-manifests",
  "  --skip <csv>           Skip comma-separated check names (repeatable)",
  "  --only <csv>           Run only comma-separated check names (repeatable)",
  "  --fail-fast            Stop after the first failing check",
  "  -h, --help             Show this help message and exit",
].join("\n");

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

function dirHasPluginManifest(absDir, depth = 0) {
  let entries;
  try {
    entries = readdirSync(absDir, { withFileTypes: true });
  } catch {
    return false;
  }
  for (const entry of entries) {
    if (entry.isFile() && MANIFEST_FILENAMES.has(entry.name)) {
      return true;
    }
  }
  if (depth >= MANIFEST_SCAN_MAX_DEPTH) {
    return false;
  }
  for (const entry of entries) {
    if (!entry.isDirectory()) continue;
    if (entry.name.startsWith(".") || SKIP_SCAN_DIRS.has(entry.name)) continue;
    if (dirHasPluginManifest(join(absDir, entry.name), depth + 1)) {
      return true;
    }
  }
  return false;
}

export function resolveManifestTrees(hexuRoot = HEXU_ROOT) {
  const found = [];
  for (const relDir of SIBLING_MANIFEST_TREES) {
    const absDir = resolve(hexuRoot, relDir);
    if (existsSync(absDir) && isDirectory(absDir) && dirHasPluginManifest(absDir)) {
      found.push(relDir);
    }
  }
  return found;
}

export const CHECKS = Object.freeze([
  {
    name: "umbrella-plugins",
    repo: "hexu",
    repoDir: ".",
    script: "scripts/check-plugin-ecosystem.mjs",
    description: "Validate umbrella plugins, README links, media assets, and SHA-256 skill parity",
    supportsSelfTest: true,
    buildArgs(options) {
      return options.selfTests
        ? ["scripts/check-plugin-ecosystem.mjs", "--self-test"]
        : ["scripts/check-plugin-ecosystem.mjs"];
    },
  },
  {
    name: "umbrella-docs",
    repo: "hexu",
    repoDir: ".",
    script: "scripts/check-docs-links.mjs",
    description: "Validate umbrella Markdown links, anchors, path hygiene, and line-number links",
    supportsSelfTest: true,
    buildArgs(options) {
      return options.selfTests
        ? ["scripts/check-docs-links.mjs", "--self-test"]
        : ["scripts/check-docs-links.mjs"];
    },
  },
  {
    name: "paseo-plugins",
    repo: "hexu-paseo",
    repoDir: "../hexu-paseo",
    script: "../hexu-paseo/scripts/check-paseo-plugins.mjs",
    description: "Validate built-in and example Paseo plugin manifests",
    supportsSelfTest: true,
    buildArgs(options) {
      return options.selfTests
        ? ["../hexu-paseo/scripts/check-paseo-plugins.mjs", "--self-test"]
        : ["../hexu-paseo/scripts/check-paseo-plugins.mjs"];
    },
  },
  {
    name: "community-registry",
    repo: "hexu-plugins",
    repoDir: "../hexu-plugins",
    script: "../hexu-plugins/scripts/check-registry.mjs",
    description: "Validate community plugin registry manifests and documentation",
    supportsSelfTest: true,
    buildArgs(options) {
      return options.selfTests
        ? ["../hexu-plugins/scripts/check-registry.mjs", "--self-test"]
        : ["../hexu-plugins/scripts/check-registry.mjs"];
    },
  },
  {
    name: "core-docs",
    repo: "hexu-core",
    repoDir: "../hexu-core",
    script: "../hexu-core/scripts/docs.mjs",
    description: "Verify hexu-core Cargo workspace graph and local Markdown links",
    supportsSelfTest: true,
    buildArgs(options) {
      return options.selfTests
        ? ["../hexu-core/scripts/docs.mjs", "--self-test"]
        : ["../hexu-core/scripts/docs.mjs", "check"];
    },
  },
  {
    name: "core-plugin-manifests",
    repo: "hexu-core",
    repoDir: "../hexu-core",
    script: "../hexu-core/scripts/check-plugin-manifests.mjs",
    description: "Validate dual plugin manifest schema self-tests and optional cross-repo plugin trees",
    supportsSelfTest: true,
    buildArgs(options, context) {
      const args = ["../hexu-core/scripts/check-plugin-manifests.mjs", "--self-test"];
      if (!options.selfTests && options.fullManifests && context.manifestTrees.length > 0) {
        args.push(...context.manifestTrees);
      }
      return args;
    },
  },
]);

const VALID_CHECK_NAMES = new Set(CHECKS.map(c => c.name));

function shellToken(token) {
  return /[\s"'\\$`]/.test(token) ? JSON.stringify(token) : token;
}

export function formatNodeCommand(args) {
  return ["node", ...args].map(shellToken).join(" ");
}

function appendCsvValues(rawValue, flagName, targetList, seenSet) {
  if (typeof rawValue !== "string" || rawValue.trim().length === 0) {
    return `${flagName} requires a non-empty comma-separated value`;
  }
  for (const part of rawValue.split(",")) {
    const item = part.trim();
    if (item.length === 0) {
      return `${flagName} contains an empty entry in ${JSON.stringify(rawValue)}`;
    }
    if (!seenSet.has(item)) {
      seenSet.add(item);
      targetList.push(item);
    }
  }
  return null;
}

export function parseCliArgs(argv) {
  const options = {
    help: false,
    list: false,
    json: false,
    selfTest: false,
    selfTests: false,
    fullManifests: false,
    failFast: false,
    skip: [],
    only: [],
    error: null,
  };

  const seenSkip = new Set();
  const seenOnly = new Set();

  const valueFlags = new Map([
    ["--skip", [options.skip, seenSkip]],
    ["--only", [options.only, seenOnly]],
  ]);

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "-h" || arg === "--help") {
      options.help = true;
      continue;
    }
    if (arg === "--list") {
      options.list = true;
      continue;
    }
    if (arg === "--json") {
      options.json = true;
      continue;
    }
    if (arg === "--self-test") {
      options.selfTest = true;
      continue;
    }
    if (arg === "--self-tests") {
      options.selfTests = true;
      continue;
    }
    if (arg === "--full-manifests") {
      options.fullManifests = true;
      continue;
    }
    if (arg === "--fail-fast") {
      options.failFast = true;
      continue;
    }

    if (valueFlags.has(arg)) {
      if (i + 1 >= argv.length || argv[i + 1].startsWith("-")) {
        options.error = `${arg} requires a comma-separated value`;
        return options;
      }
      const [list, seen] = valueFlags.get(arg);
      const err = appendCsvValues(argv[++i], arg, list, seen);
      if (err) {
        options.error = err;
        return options;
      }
      continue;
    }

    const eqIndex = arg.indexOf("=");
    if (eqIndex > 0) {
      const flag = arg.slice(0, eqIndex);
      if (valueFlags.has(flag)) {
        const [list, seen] = valueFlags.get(flag);
        const err = appendCsvValues(arg.slice(eqIndex + 1), flag, list, seen);
        if (err) {
          options.error = err;
          return options;
        }
        continue;
      }
    }

    options.error = `Unknown argument: ${arg}`;
    return options;
  }

  for (const name of options.only) {
    if (!VALID_CHECK_NAMES.has(name)) {
      options.error = `Unknown check in --only: ${JSON.stringify(name)} (valid checks: ${CHECKS.map(c => c.name).join(", ")})`;
      return options;
    }
  }
  for (const name of options.skip) {
    if (!VALID_CHECK_NAMES.has(name)) {
      options.error = `Unknown check in --skip: ${JSON.stringify(name)} (valid checks: ${CHECKS.map(c => c.name).join(", ")})`;
      return options;
    }
  }

  return options;
}

function checkAvailability(check, hexuRoot) {
  const absRepoDir = resolve(hexuRoot, check.repoDir);
  if (!existsSync(absRepoDir) || !isDirectory(absRepoDir)) {
    return {
      available: false,
      reason: `sibling repo not checked out (${check.repoDir})`,
    };
  }
  const absScript = resolve(hexuRoot, check.script);
  if (!existsSync(absScript) || !isRegularFile(absScript)) {
    return {
      available: false,
      reason: `validator script not found (${check.script})`,
    };
  }
  return { available: true, reason: null };
}

export function buildCheckPlan(options, { hexuRoot = HEXU_ROOT } = {}) {
  const onlySet = options.only.length > 0 ? new Set(options.only) : null;
  const skipSet = new Set(options.skip);
  const manifestTrees =
    !options.selfTests && options.fullManifests
      ? resolveManifestTrees(hexuRoot)
      : [];

  const context = { manifestTrees };

  const entries = CHECKS.map(check => {
    const availability = checkAvailability(check, hexuRoot);
    let selected = true;
    let skipReason = null;

    if (onlySet !== null && !onlySet.has(check.name)) {
      selected = false;
      skipReason = "not in --only";
    } else if (skipSet.has(check.name)) {
      selected = false;
      skipReason = "skipped via --skip";
    } else if (options.selfTests && !check.supportsSelfTest) {
      selected = false;
      skipReason = "no --self-test support";
    } else if (!availability.available) {
      selected = false;
      skipReason = availability.reason;
    }

    const args = selected ? check.buildArgs(options, context) : [];
    const command = selected ? formatNodeCommand(args) : null;

    return {
      name: check.name,
      repo: check.repo,
      repoDir: check.repoDir,
      script: check.script,
      description: check.description,
      supportsSelfTest: check.supportsSelfTest,
      available: availability.available,
      selected,
      skipReason,
      args,
      command,
    };
  });

  return {
    mode: options.selfTests ? "self-tests" : "health",
    fullManifests: options.fullManifests && !options.selfTests,
    manifestTrees,
    entries,
  };
}

function extractSummaryLine(stdout, stderr, ok, exitCode, signal) {
  const primary = ok ? stdout : stderr || stdout;
  const lines = primary
    .split(/\r?\n/)
    .map(line => line.trim())
    .filter(Boolean);
  if (lines.length > 0) {
    return lines[lines.length - 1];
  }
  const fallback = (ok ? stderr : stdout)
    .split(/\r?\n/)
    .map(line => line.trim())
    .filter(Boolean);
  if (fallback.length > 0) {
    return fallback[fallback.length - 1];
  }
  if (ok) return "ok";
  if (signal) return `terminated by signal ${signal}`;
  return `exited with code ${exitCode ?? 1}`;
}

export function runCheck(entry, { hexuRoot = HEXU_ROOT, env = process.env } = {}) {
  const startNs = process.hrtime.bigint();
  const proc = spawnSync(process.execPath, entry.args, {
    cwd: hexuRoot,
    env,
    encoding: "utf8",
    maxBuffer: MAX_BUFFER_BYTES,
    stdio: ["ignore", "pipe", "pipe"],
  });
  const durationMs = Math.round(Number(process.hrtime.bigint() - startNs) / 1e6);

  const stdout = typeof proc.stdout === "string" ? proc.stdout : "";
  let stderr = typeof proc.stderr === "string" ? proc.stderr : "";
  if (proc.error) {
    const errMsg = proc.error instanceof Error ? proc.error.message : String(proc.error);
    stderr = stderr ? `${stderr}\n${errMsg}` : errMsg;
  }

  const exitCode = proc.status;
  const signal = proc.signal ?? null;
  const ok = !proc.error && exitCode === 0;
  const summary = extractSummaryLine(stdout, stderr, ok, exitCode, signal);

  return {
    name: entry.name,
    repo: entry.repo,
    script: entry.script,
    supportsSelfTest: entry.supportsSelfTest,
    available: entry.available,
    status: ok ? "passed" : "failed",
    exitCode: exitCode ?? (ok ? 0 : 1),
    signal,
    durationMs,
    command: entry.command,
    args: entry.args,
    summary,
    stdout: stdout.trimEnd(),
    stderr: stderr.trimEnd(),
  };
}

export function runEcosystemHealth(options, { hexuRoot = HEXU_ROOT, env = process.env } = {}) {
  const plan = buildCheckPlan(options, { hexuRoot });
  const totalStartNs = process.hrtime.bigint();
  const results = [];
  let haltedByFailFast = false;

  for (const entry of plan.entries) {
    if (!entry.selected) {
      results.push({
        name: entry.name,
        repo: entry.repo,
        script: entry.script,
        supportsSelfTest: entry.supportsSelfTest,
        available: entry.available,
        status: "skipped",
        exitCode: null,
        signal: null,
        durationMs: 0,
        command: null,
        args: [],
        summary: entry.skipReason,
        stdout: "",
        stderr: "",
      });
      continue;
    }

    if (haltedByFailFast) {
      results.push({
        name: entry.name,
        repo: entry.repo,
        script: entry.script,
        supportsSelfTest: entry.supportsSelfTest,
        available: entry.available,
        status: "skipped",
        exitCode: null,
        signal: null,
        durationMs: 0,
        command: entry.command,
        args: entry.args,
        summary: "skipped due to --fail-fast",
        stdout: "",
        stderr: "",
      });
      continue;
    }

    const result = runCheck(entry, { hexuRoot, env });
    results.push(result);
    if (result.status === "failed" && options.failFast) {
      haltedByFailFast = true;
    }
  }

  const totalDurationMs = Math.round(Number(process.hrtime.bigint() - totalStartNs) / 1e6);
  const available = plan.entries.filter(e => e.available).length;
  const selected = plan.entries.filter(e => e.selected).length;
  const passed = results.filter(r => r.status === "passed").length;
  const failed = results.filter(r => r.status === "failed").length;
  const skipped = results.filter(r => r.status === "skipped").length;

  return {
    ok: failed === 0 && selected > 0,
    mode: plan.mode,
    failFast: options.failFast,
    fullManifests: plan.fullManifests,
    manifestTrees: plan.manifestTrees,
    totalDurationMs,
    counts: {
      total: results.length,
      available,
      selected,
      passed,
      failed,
      skipped,
    },
    checks: results,
  };
}

function formatDuration(ms) {
  if (ms < 1000) return `${ms} ms`;
  return `${(ms / 1000).toFixed(2)} s`;
}

function padRight(str, width) {
  return str.length >= width ? str : str + " ".repeat(width - str.length);
}

function padLeft(str, width) {
  return str.length >= width ? str : " ".repeat(width - str.length) + str;
}

function printList(plan, options, { log = console.log } = {}) {
  if (options.json) {
    log(
      JSON.stringify(
        {
          mode: plan.mode,
          fullManifests: plan.fullManifests,
          manifestTrees: plan.manifestTrees,
          checks: plan.entries,
        },
        null,
        2,
      ),
    );
    return;
  }

  const nameWidth = Math.max("Check".length, ...plan.entries.map(e => e.name.length));
  const repoWidth = Math.max("Repo".length, ...plan.entries.map(e => e.repo.length));
  const statusWidth = "Selected".length;
  const selfTestWidth = "Self-test".length;

  log(
    `${padRight("Check", nameWidth)}  ${padRight("Repo", repoWidth)}  ${padRight("Selected", statusWidth)}  ${padRight("Self-test", selfTestWidth)}  Command`,
  );
  log(
    `${"-".repeat(nameWidth)}  ${"-".repeat(repoWidth)}  ${"-".repeat(statusWidth)}  ${"-".repeat(selfTestWidth)}  ${"-".repeat(56)}`,
  );

  for (const entry of plan.entries) {
    const sel = entry.selected ? "yes" : "no";
    const st = entry.supportsSelfTest ? "yes" : "no";
    const cmd = entry.selected ? entry.command : `(${entry.skipReason})`;
    log(
      `${padRight(entry.name, nameWidth)}  ${padRight(entry.repo, repoWidth)}  ${padRight(sel, statusWidth)}  ${padRight(st, selfTestWidth)}  ${cmd}`,
    );
  }

  const selectedCount = plan.entries.filter(e => e.selected).length;
  log("");
  log(
    `Selected ${selectedCount}/${plan.entries.length} ${plan.mode === "self-tests" ? "self-test " : ""}checks.`,
  );
  if (plan.fullManifests) {
    if (plan.manifestTrees.length > 0) {
      log(`Sibling manifest trees: ${plan.manifestTrees.join(", ")}`);
    } else {
      log("Sibling manifest trees: none discovered");
    }
  }
}

function printHumanReport(report, { log = console.log, error = console.error } = {}) {
  const nameWidth = Math.max("Check".length, ...report.checks.map(c => c.name.length));
  const repoWidth = Math.max("Repo".length, ...report.checks.map(c => c.repo.length));
  const statusWidth = Math.max("Status".length, 6);
  const durWidth = Math.max(
    "Duration".length,
    ...report.checks.map(c => (c.status === "skipped" ? "-" : formatDuration(c.durationMs)).length),
  );

  log(
    `${padRight("Check", nameWidth)}  ${padRight("Repo", repoWidth)}  ${padRight("Status", statusWidth)}  ${padLeft("Duration", durWidth)}  Summary`,
  );
  log(
    `${"-".repeat(nameWidth)}  ${"-".repeat(repoWidth)}  ${"-".repeat(statusWidth)}  ${"-".repeat(durWidth)}  ${"-".repeat(56)}`,
  );

  for (const check of report.checks) {
    const statusLabel =
      check.status === "passed" ? "PASS" : check.status === "failed" ? "FAIL" : "SKIP";
    const durLabel = check.status === "skipped" ? "-" : formatDuration(check.durationMs);
    log(
      `${padRight(check.name, nameWidth)}  ${padRight(check.repo, repoWidth)}  ${padRight(statusLabel, statusWidth)}  ${padLeft(durLabel, durWidth)}  ${check.summary}`,
    );
  }

  log(
    `${"-".repeat(nameWidth)}  ${"-".repeat(repoWidth)}  ${"-".repeat(statusWidth)}  ${"-".repeat(durWidth)}  ${"-".repeat(56)}`,
  );

  const { passed, failed, skipped, selected } = report.counts;
  const modeLabel = report.mode === "self-tests" ? "self-test checks" : "checks";
  const summaryFooter =
    `${passed}/${selected} ${modeLabel} passed, ${failed} failed, ${skipped} skipped ` +
    `(${formatDuration(report.totalDurationMs)})`;

  if (report.fullManifests) {
    if (report.manifestTrees.length > 0) {
      log(`Sibling manifest trees: ${report.manifestTrees.join(", ")}`);
    } else {
      log("Sibling manifest trees: none discovered");
    }
  }

  if (report.ok) {
    log(`PASS: ${summaryFooter}`);
    return;
  }

  error(`FAIL: ${summaryFooter}`);
  for (const check of report.checks) {
    if (check.status !== "failed") continue;
    error("");
    error(`=== FAIL: ${check.name} (${check.command}) ===`);
    if (check.stdout) {
      error(check.stdout);
    }
    if (check.stderr) {
      error(check.stderr);
    }
  }
}

function makeSyntheticValidatorScript(checkName) {
  return [
    'import { writeFileSync } from "node:fs";',
    `const name = ${JSON.stringify(checkName)};`,
    'const failSet = new Set((process.env.HEXU_ST_FAIL || "").split(",").filter(Boolean));',
    'const markerPath = process.env.HEXU_ST_MARKER;',
    'const markerWatch = new Set((process.env.HEXU_ST_MARKER_CHECKS || "").split(",").filter(Boolean));',
    'if (markerPath && markerWatch.has(name)) writeFileSync(markerPath, name);',
    'if (failSet.has(name)) {',
    '  console.error(`synthetic failure in ${name}`);',
    '  process.exit(1);',
    '}',
    'console.log(`synthetic ok ${name} args=${JSON.stringify(process.argv.slice(2))}`);',
  ].join("\n") + "\n";
}

function writeSyntheticFile(absPath, content) {
  mkdirSync(resolve(absPath, ".."), { recursive: true });
  writeFileSync(absPath, content, "utf8");
}

function captureCli(argv, { hexuRoot = HEXU_ROOT, env = process.env } = {}) {
  const stdoutLines = [];
  const stderrLines = [];
  const exitCode = main(argv, {
    hexuRoot,
    env,
    log: line => stdoutLines.push(String(line)),
    error: line => stderrLines.push(String(line)),
  });
  return {
    exitCode,
    stdout: stdoutLines.join("\n"),
    stderr: stderrLines.join("\n"),
  };
}

export function runSelfTest() {
  const totalStartNs = process.hrtime.bigint();
  const cases = [];

  function testCase(name, fn) {
    const startNs = process.hrtime.bigint();
    try {
      const outcome = fn();
      const durationMs = Math.round(Number(process.hrtime.bigint() - startNs) / 1e6);
      if (outcome && outcome.ok) {
        cases.push({ name, status: "passed", durationMs });
      } else {
        cases.push({
          name,
          status: "failed",
          durationMs,
          detail: outcome?.detail ?? "assertion failed",
        });
      }
    } catch (err) {
      const durationMs = Math.round(Number(process.hrtime.bigint() - startNs) / 1e6);
      cases.push({
        name,
        status: "failed",
        durationMs,
        detail: err instanceof Error ? err.message : String(err),
      });
    }
  }

  // 1. Pure CLI flag parsing tests
  testCase("parses default CLI options with no arguments", () => {
    const opts = parseCliArgs([]);
    const ok =
      opts.error === null &&
      !opts.help &&
      !opts.list &&
      !opts.json &&
      !opts.selfTest &&
      !opts.selfTests &&
      !opts.fullManifests &&
      !opts.failFast &&
      opts.skip.length === 0 &&
      opts.only.length === 0;
    return ok ? { ok: true } : { ok: false, detail: JSON.stringify(opts) };
  });

  testCase("parses boolean flags and keeps --self-test distinct from --self-tests", () => {
    const st = parseCliArgs(["--self-test", "--json"]);
    const sts = parseCliArgs(["--self-tests", "--list", "--full-manifests", "--fail-fast", "-h"]);
    const ok =
      st.error === null &&
      st.selfTest === true &&
      st.selfTests === false &&
      st.json === true &&
      sts.error === null &&
      sts.selfTest === false &&
      sts.selfTests === true &&
      sts.list === true &&
      sts.fullManifests === true &&
      sts.failFast === true &&
      sts.help === true;
    return ok ? { ok: true } : { ok: false, detail: JSON.stringify({ st, sts }) };
  });

  testCase("parses --skip and --only CSV, equals syntax, repetition, and deduplication", () => {
    const opts = parseCliArgs([
      "--skip",
      "core-docs,paseo-plugins",
      "--skip=paseo-plugins,community-registry",
      "--only=umbrella-plugins,core-docs",
      "--only",
      "umbrella-plugins",
    ]);
    const ok =
      opts.error === null &&
      JSON.stringify(opts.skip) === JSON.stringify(["core-docs", "paseo-plugins", "community-registry"]) &&
      JSON.stringify(opts.only) === JSON.stringify(["umbrella-plugins", "core-docs"]);
    return ok ? { ok: true } : { ok: false, detail: JSON.stringify(opts) };
  });

  testCase("rejects unknown flags, unknown check names, missing values, and empty CSV entries", () => {
    const badFlag = parseCliArgs(["--not-a-flag"]);
    const badOnly = parseCliArgs(["--only", "nonexistent-check"]);
    const badSkip = parseCliArgs(["--skip=nonexistent-check"]);
    const missingVal = parseCliArgs(["--skip", "--json"]);
    const emptyCsv = parseCliArgs(["--only", "umbrella-plugins,"]);
    const ok =
      Boolean(badFlag.error?.includes("Unknown argument")) &&
      Boolean(badOnly.error?.includes("Unknown check in --only")) &&
      Boolean(badSkip.error?.includes("Unknown check in --skip")) &&
      Boolean(missingVal.error?.includes("requires a comma-separated value")) &&
      Boolean(emptyCsv.error?.includes("empty entry"));
    return ok
      ? { ok: true }
      : { ok: false, detail: JSON.stringify({ badFlag, badOnly, badSkip, missingVal, emptyCsv }) };
  });

  testCase("CLI entrypoint fails closed with non-zero exit code on unknown flag", () => {
    const proc = spawnSync(process.execPath, [SCRIPT_PATH, "--unknown-self-test-flag"], {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
    });
    const ok =
      !proc.error &&
      proc.status === 2 &&
      proc.stderr.includes("Unknown argument: --unknown-self-test-flag");
    return ok
      ? { ok: true }
      : { ok: false, detail: `status=${proc.status}, stderr=${JSON.stringify(proc.stderr)}` };
  });

  testCase("formatNodeCommand quotes whitespace tokens without altering plain tokens", () => {
    const cmd = formatNodeCommand(["scripts/a.mjs", "--flag", "path with spaces"]);
    const expected = 'node scripts/a.mjs --flag "path with spaces"';
    return cmd === expected ? { ok: true } : { ok: false, detail: `got ${JSON.stringify(cmd)}` };
  });

  // 2. Synthetic mini-repo trees in os.tmpdir() (always cleaned up in finally)
  const tmpRoot = mkdtempSync(join(tmpdir(), "hexu-ecosystem-health-test-"));
  try {
    // Tree A: only hexu present; sibling repos (hexu-paseo, hexu-plugins, hexu-core) absent
    const treeAHexu = join(tmpRoot, "tree-absent", "hexu");
    writeSyntheticFile(
      join(treeAHexu, "scripts/check-plugin-ecosystem.mjs"),
      makeSyntheticValidatorScript("umbrella-plugins"),
    );
    writeSyntheticFile(
      join(treeAHexu, "scripts/check-docs-links.mjs"),
      makeSyntheticValidatorScript("umbrella-docs"),
    );

    testCase("gracefully skips absent sibling repos (hexu-paseo, hexu-plugins, hexu-core) and runs umbrella checks", () => {
      const plan = buildCheckPlan(parseCliArgs([]), { hexuRoot: treeAHexu });
      const byName = new Map(plan.entries.map(e => [e.name, e]));
      const absentNames = ["paseo-plugins", "community-registry", "core-docs", "core-plugin-manifests"];
      const planOk =
        byName.get("umbrella-plugins")?.selected === true &&
        byName.get("umbrella-plugins")?.available === true &&
        byName.get("umbrella-docs")?.selected === true &&
        byName.get("umbrella-docs")?.available === true &&
        absentNames.every(n => {
          const e = byName.get(n);
          return e && !e.available && !e.selected && e.skipReason.includes("sibling repo not checked out");
        });

      const report = runEcosystemHealth(parseCliArgs([]), { hexuRoot: treeAHexu });
      const runOk =
        report.ok === true &&
        report.counts.total === 6 &&
        report.counts.available === 2 &&
        report.counts.selected === 2 &&
        report.counts.passed === 2 &&
        report.counts.failed === 0 &&
        report.counts.skipped === 4;

      return planOk && runOk
        ? { ok: true }
        : { ok: false, detail: JSON.stringify({ planOk, counts: report.counts, checks: report.checks }) };
    });

    // Tree C: sibling repo directory exists, but validator script is missing
    const treeCHexu = join(tmpRoot, "tree-missing-script", "hexu");
    mkdirSync(join(tmpRoot, "tree-missing-script", "hexu-paseo"), { recursive: true });
    writeSyntheticFile(
      join(treeCHexu, "scripts/check-plugin-ecosystem.mjs"),
      makeSyntheticValidatorScript("umbrella-plugins"),
    );

    testCase("skips sibling repo gracefully when directory exists but validator script is absent", () => {
      const plan = buildCheckPlan(parseCliArgs([]), { hexuRoot: treeCHexu });
      const paseo = plan.entries.find(e => e.name === "paseo-plugins");
      const ok =
        Boolean(paseo) &&
        paseo.available === false &&
        paseo.selected === false &&
        paseo.skipReason.includes("validator script not found");
      return ok ? { ok: true } : { ok: false, detail: JSON.stringify(paseo) };
    });

    // Tree B: full synthetic workspace with all sibling repos + manifest discovery fixtures
    const treeBRoot = join(tmpRoot, "tree-full");
    const treeBHexu = join(treeBRoot, "hexu");
    for (const check of CHECKS) {
      writeSyntheticFile(resolve(treeBHexu, check.script), makeSyntheticValidatorScript(check.name));
    }

    // Manifest discovery fixtures inside Tree B:
    // Should be discovered:
    //   1. plugins (depth 1: hexu-plugin.json)
    //   2. examples/plugins (depth 2: paseo-plugin.json)
    //   3. ../hexu-paseo/plugins (depth 3: hexu-plugin.json at max scan depth)
    // Should NOT be discovered:
    //   - ../hexu-paseo/plugin-examples (empty dir, no manifests)
    //   - ../hexu-plugins/plugins (manifests only inside node_modules/ and .hidden/)
    //   - ../hexu-ui/bundled-plugins (manifest at depth 4, deeper than MANIFEST_SCAN_MAX_DEPTH=3)
    writeSyntheticFile(join(treeBHexu, "plugins/alpha/hexu-plugin.json"), '{"id":"alpha"}\n');
    writeSyntheticFile(
      join(treeBHexu, "examples/plugins/starter/nested/paseo-plugin.json"),
      '{"id":"starter"}\n',
    );
    writeSyntheticFile(
      join(treeBRoot, "hexu-paseo/plugins/a/b/c/hexu-plugin.json"),
      '{"id":"depth-3"}\n',
    );
    mkdirSync(join(treeBRoot, "hexu-paseo/plugin-examples/empty-plugin"), { recursive: true });
    writeSyntheticFile(
      join(treeBRoot, "hexu-plugins/plugins/node_modules/pkg/hexu-plugin.json"),
      '{"id":"ignored-nm"}\n',
    );
    writeSyntheticFile(
      join(treeBRoot, "hexu-plugins/plugins/.hidden/pkg/paseo-plugin.json"),
      '{"id":"ignored-dot"}\n',
    );
    writeSyntheticFile(
      join(treeBRoot, "hexu-ui/bundled-plugins/a/b/c/d/hexu-plugin.json"),
      '{"id":"too-deep"}\n',
    );

    const expectedManifestTrees = ["plugins", "examples/plugins", "../hexu-paseo/plugins"];

    testCase("--full-manifests discovers valid sibling manifest trees and ignores empty/hidden/node_modules/deep dirs", () => {
      const discovered = resolveManifestTrees(treeBHexu);
      const planFull = buildCheckPlan(parseCliArgs(["--full-manifests"]), { hexuRoot: treeBHexu });
      const planDefault = buildCheckPlan(parseCliArgs([]), { hexuRoot: treeBHexu });
      const manifestEntryFull = planFull.entries.find(e => e.name === "core-plugin-manifests");
      const manifestEntryDefault = planDefault.entries.find(e => e.name === "core-plugin-manifests");

      const ok =
        JSON.stringify(discovered) === JSON.stringify(expectedManifestTrees) &&
        planFull.fullManifests === true &&
        JSON.stringify(planFull.manifestTrees) === JSON.stringify(expectedManifestTrees) &&
        JSON.stringify(manifestEntryFull?.args) ===
          JSON.stringify([
            "../hexu-core/scripts/check-plugin-manifests.mjs",
            "--self-test",
            ...expectedManifestTrees,
          ]) &&
        planDefault.fullManifests === false &&
        planDefault.manifestTrees.length === 0 &&
        JSON.stringify(manifestEntryDefault?.args) ===
          JSON.stringify(["../hexu-core/scripts/check-plugin-manifests.mjs", "--self-test"]);

      return ok
        ? { ok: true }
        : {
            ok: false,
            detail: JSON.stringify({
              discovered,
              fullArgs: manifestEntryFull?.args,
              defaultArgs: manifestEntryDefault?.args,
            }),
          };
    });

    testCase("--list and --list --json report planned checks without executing them", () => {
      const jsonRes = captureCli(["--list", "--json", "--full-manifests"], { hexuRoot: treeBHexu });
      const parsed = JSON.parse(jsonRes.stdout);
      const textRes = captureCli(["--list"], { hexuRoot: treeBHexu });
      const ok =
        jsonRes.exitCode === 0 &&
        parsed.mode === "health" &&
        parsed.fullManifests === true &&
        JSON.stringify(parsed.manifestTrees) === JSON.stringify(expectedManifestTrees) &&
        parsed.checks.length === 6 &&
        parsed.checks.every(c => c.selected === true) &&
        textRes.exitCode === 0 &&
        textRes.stdout.includes("Selected 6/6 checks.") &&
        textRes.stdout.includes("umbrella-plugins") &&
        textRes.stdout.includes("umbrella-docs");
      return ok ? { ok: true } : { ok: false, detail: JSON.stringify({ jsonRes, textRes }) };
    });

    testCase("--self-tests selects all 6 checks with --self-test args and ignores --full-manifests", () => {
      const plan = buildCheckPlan(parseCliArgs(["--self-tests", "--full-manifests"]), {
        hexuRoot: treeBHexu,
      });
      const livePlan = buildCheckPlan(parseCliArgs([]), { hexuRoot: treeBHexu });
      const umbrella = plan.entries.find(e => e.name === "umbrella-plugins");
      const umbrellaDocs = plan.entries.find(e => e.name === "umbrella-docs");
      const coreDocs = plan.entries.find(e => e.name === "core-docs");
      const manifests = plan.entries.find(e => e.name === "core-plugin-manifests");
      const liveUmbrellaDocs = livePlan.entries.find(e => e.name === "umbrella-docs");
      const liveCoreDocs = livePlan.entries.find(e => e.name === "core-docs");
      const selectedNames = plan.entries.filter(e => e.selected).map(e => e.name);
      const ok =
        plan.mode === "self-tests" &&
        plan.fullManifests === false &&
        plan.manifestTrees.length === 0 &&
        selectedNames.length === 6 &&
        plan.entries.every(e => e.selected && e.supportsSelfTest && e.args.includes("--self-test")) &&
        JSON.stringify(umbrella?.args) ===
          JSON.stringify(["scripts/check-plugin-ecosystem.mjs", "--self-test"]) &&
        JSON.stringify(umbrellaDocs?.args) ===
          JSON.stringify(["scripts/check-docs-links.mjs", "--self-test"]) &&
        JSON.stringify(coreDocs?.args) ===
          JSON.stringify(["../hexu-core/scripts/docs.mjs", "--self-test"]) &&
        JSON.stringify(manifests?.args) ===
          JSON.stringify(["../hexu-core/scripts/check-plugin-manifests.mjs", "--self-test"]) &&
        JSON.stringify(liveUmbrellaDocs?.args) === JSON.stringify(["scripts/check-docs-links.mjs"]) &&
        JSON.stringify(liveCoreDocs?.args) ===
          JSON.stringify(["../hexu-core/scripts/docs.mjs", "check"]);
      return ok ? { ok: true } : { ok: false, detail: JSON.stringify({ plan, livePlan }) };
    });

    testCase("--only and --skip filter check selection and zero selected checks exits 2", () => {
      const plan = buildCheckPlan(
        parseCliArgs(["--only", "umbrella-plugins,paseo-plugins", "--skip", "paseo-plugins"]),
        { hexuRoot: treeBHexu },
      );
      const byName = new Map(plan.entries.map(e => [e.name, e]));
      const filterOk =
        byName.get("umbrella-plugins")?.selected === true &&
        byName.get("paseo-plugins")?.selected === false &&
        byName.get("paseo-plugins")?.skipReason === "skipped via --skip" &&
        byName.get("core-docs")?.skipReason === "not in --only";

      const emptyRun = captureCli(["--only", "core-docs", "--skip", "core-docs", "--json"], {
        hexuRoot: treeBHexu,
      });
      const parsed = JSON.parse(emptyRun.stdout);
      const emptySelfTestsRun = captureCli(["--only", "core-docs", "--self-tests", "--json"], {
        hexuRoot: treeAHexu,
      });
      const parsedSelfTests = JSON.parse(emptySelfTestsRun.stdout);
      const emptyOk =
        emptyRun.exitCode === 2 &&
        parsed.ok === false &&
        parsed.counts?.selected === 0 &&
        emptySelfTestsRun.exitCode === 2 &&
        parsedSelfTests.ok === false &&
        parsedSelfTests.counts?.selected === 0;

      return filterOk && emptyOk
        ? { ok: true }
        : { ok: false, detail: JSON.stringify({ filterOk, emptyRun, emptySelfTestsRun }) };
    });

    testCase("runs checks across present sibling repos (hexu-paseo, hexu-plugins, hexu-core) and forwards --full-manifests trees", () => {
      const planAll = buildCheckPlan(parseCliArgs(["--full-manifests"]), { hexuRoot: treeBHexu });
      const allSixSelected =
        planAll.entries.length === 6 && planAll.entries.every(e => e.available && e.selected);
      const res = captureCli(
        [
          "--full-manifests",
          "--json",
          "--only",
          "umbrella-docs,paseo-plugins,community-registry,core-plugin-manifests",
        ],
        { hexuRoot: treeBHexu },
      );
      const report = JSON.parse(res.stdout);
      const umbrellaDocsCheck = report.checks.find(c => c.name === "umbrella-docs");
      const manifestCheck = report.checks.find(c => c.name === "core-plugin-manifests");
      const expectedArgsJson = JSON.stringify(["--self-test", ...expectedManifestTrees]);

      const stRes = captureCli(["--self-tests", "--json"], { hexuRoot: treeBHexu });
      const stReport = JSON.parse(stRes.stdout);
      const stUmbrellaDocs = stReport.checks.find(c => c.name === "umbrella-docs");
      const stCoreDocs = stReport.checks.find(c => c.name === "core-docs");

      const ok =
        allSixSelected &&
        res.exitCode === 0 &&
        report.ok === true &&
        report.fullManifests === true &&
        report.counts.total === 6 &&
        report.counts.available === 6 &&
        report.counts.selected === 4 &&
        report.counts.passed === 4 &&
        report.counts.failed === 0 &&
        report.counts.skipped === 2 &&
        Boolean(umbrellaDocsCheck?.stdout.includes("args=[]")) &&
        Boolean(manifestCheck?.stdout.includes(`args=${expectedArgsJson}`)) &&
        stRes.exitCode === 0 &&
        stReport.ok === true &&
        stReport.counts.total === 6 &&
        stReport.counts.selected === 6 &&
        stReport.counts.passed === 6 &&
        stReport.counts.failed === 0 &&
        stReport.counts.skipped === 0 &&
        Boolean(stUmbrellaDocs?.stdout.includes('args=["--self-test"]')) &&
        Boolean(stCoreDocs?.stdout.includes('args=["--self-test"]'));
      return ok
        ? { ok: true }
        : {
            ok: false,
            detail: JSON.stringify({
              allSixSelected,
              exitCode: res.exitCode,
              report,
              stExitCode: stRes.exitCode,
              stReport,
            }),
          };
    });

    testCase("propagates non-zero check failure as ok:false and exit code 1 while running remaining checks", () => {
      const res = captureCli(["--json", "--only", "paseo-plugins,community-registry"], {
        hexuRoot: treeBHexu,
        env: { ...process.env, HEXU_ST_FAIL: "paseo-plugins" },
      });
      const report = JSON.parse(res.stdout);
      const paseo = report.checks.find(c => c.name === "paseo-plugins");
      const registry = report.checks.find(c => c.name === "community-registry");
      const ok =
        res.exitCode === 1 &&
        report.ok === false &&
        report.counts.passed === 1 &&
        report.counts.failed === 1 &&
        paseo?.status === "failed" &&
        paseo?.exitCode === 1 &&
        paseo?.summary.includes("synthetic failure in paseo-plugins") &&
        registry?.status === "passed" &&
        registry?.exitCode === 0;
      return ok
        ? { ok: true }
        : { ok: false, detail: JSON.stringify({ exitCode: res.exitCode, report }) };
    });

    testCase("--fail-fast stops immediately after first failing check and skips subsequent checks", () => {
      const markerPath = join(tmpRoot, "fail-fast-should-not-exist.marker");
      const res = captureCli(
        ["--fail-fast", "--json", "--only", "paseo-plugins,community-registry,core-docs"],
        {
          hexuRoot: treeBHexu,
          env: {
            ...process.env,
            HEXU_ST_FAIL: "paseo-plugins",
            HEXU_ST_MARKER: markerPath,
            HEXU_ST_MARKER_CHECKS: "community-registry,core-docs",
          },
        },
      );
      const report = JSON.parse(res.stdout);
      const paseo = report.checks.find(c => c.name === "paseo-plugins");
      const registry = report.checks.find(c => c.name === "community-registry");
      const coreDocs = report.checks.find(c => c.name === "core-docs");
      const ok =
        res.exitCode === 1 &&
        report.ok === false &&
        report.failFast === true &&
        report.counts.passed === 0 &&
        report.counts.failed === 1 &&
        paseo?.status === "failed" &&
        registry?.status === "skipped" &&
        registry?.summary === "skipped due to --fail-fast" &&
        coreDocs?.status === "skipped" &&
        coreDocs?.summary === "skipped due to --fail-fast" &&
        !existsSync(markerPath);
      return ok
        ? { ok: true }
        : {
            ok: false,
            detail: JSON.stringify({
              exitCode: res.exitCode,
              markerExists: existsSync(markerPath),
              report,
            }),
          };
    });
  } finally {
    rmSync(tmpRoot, { recursive: true, force: true });
  }

  testCase("zero external dependencies and zero hardcoded user-home paths in runner source", () => {
    const source = readFileSync(SCRIPT_PATH, "utf8");
    const externalImports = [...source.matchAll(/^\s*import\s+[\s\S]*?from\s+["']([^"']+)["']/gm)]
      .map(m => m[1])
      .filter(spec => !spec.startsWith("node:"));
    const forbiddenPrefixes = [`/${"home"}/`, `/${"Users"}/`];
    const matchedPrefixes = forbiddenPrefixes.filter(prefix => source.includes(prefix));
    const ok = externalImports.length === 0 && matchedPrefixes.length === 0;
    return ok
      ? { ok: true }
      : { ok: false, detail: JSON.stringify({ externalImports, matchedPrefixes }) };
  });

  const durationMs = Math.round(Number(process.hrtime.bigint() - totalStartNs) / 1e6);
  const passed = cases.filter(c => c.status === "passed").length;
  const failed = cases.filter(c => c.status === "failed").length;

  return {
    ok: failed === 0,
    mode: "self-test",
    durationMs,
    total: cases.length,
    passed,
    failed,
    cases,
  };
}

function main(
  argv = process.argv.slice(2),
  { hexuRoot = HEXU_ROOT, env = process.env, log = console.log, error = console.error } = {},
) {
  const options = parseCliArgs(argv);

  if (options.help) {
    log(USAGE);
    return 0;
  }

  if (options.error) {
    error(`Error: ${options.error}`);
    error("Run with --help for usage.");
    return 2;
  }

  if (options.selfTest) {
    const selfTestReport = runSelfTest();
    if (options.json) {
      log(JSON.stringify(selfTestReport, null, 2));
    } else {
      for (const tc of selfTestReport.cases) {
        if (tc.status === "failed") {
          error(`FAIL [self-test] ${tc.name}: ${tc.detail}`);
        }
      }
      if (selfTestReport.ok) {
        log(
          `Self-test passed (${selfTestReport.passed}/${selfTestReport.total} cases, ${formatDuration(selfTestReport.durationMs)}).`,
        );
      } else {
        error(
          `Self-test failed (${selfTestReport.passed}/${selfTestReport.total} passed, ${selfTestReport.failed} failed, ${formatDuration(selfTestReport.durationMs)}).`,
        );
      }
    }
    return selfTestReport.ok ? 0 : 1;
  }

  const plan = buildCheckPlan(options, { hexuRoot });

  if (options.list) {
    printList(plan, options, { log });
    return 0;
  }

  const selectedCount = plan.entries.filter(e => e.selected).length;
  if (selectedCount === 0) {
    const msg = options.selfTests
      ? "No selected checks support --self-test (or required sibling repos are missing)."
      : "No selected checks are available to run.";
    if (options.json) {
      log(
        JSON.stringify(
          {
            ok: false,
            error: msg,
            mode: plan.mode,
            fullManifests: plan.fullManifests,
            manifestTrees: plan.manifestTrees,
            counts: {
              total: plan.entries.length,
              available: plan.entries.filter(e => e.available).length,
              selected: 0,
              passed: 0,
              failed: 0,
              skipped: plan.entries.length,
            },
            checks: plan.entries,
          },
          null,
          2,
        ),
      );
    } else {
      error(`Error: ${msg}`);
    }
    return 2;
  }

  const report = runEcosystemHealth(options, { hexuRoot, env });

  if (options.json) {
    log(JSON.stringify(report, null, 2));
  } else {
    printHumanReport(report, { log, error });
  }

  return report.ok ? 0 : 1;
}

let isEntrypoint = false;
if (process.argv[1] !== undefined) {
  try {
    isEntrypoint =
      realpathSync(fileURLToPath(import.meta.url)) === realpathSync(resolve(process.argv[1]));
  } catch {
    isEntrypoint = resolve(fileURLToPath(import.meta.url)) === resolve(process.argv[1]);
  }
}

if (isEntrypoint) {
  const exitCode = main();
  if (exitCode !== 0) {
    process.exitCode = exitCode;
  }
}
