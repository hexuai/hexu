#!/usr/bin/env node
// Offline skills parity and ownership-boundary checker.
// Compares hexu/skills with hexu-cli/skills, and an optional UI skills tree
// with hexu-cli/ui-skills. Read-only against repository files.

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
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT_PATH = fileURLToPath(import.meta.url);
const HEXU_ROOT = resolve(dirname(SCRIPT_PATH), "..");
const WORKSPACE_ROOT = resolve(HEXU_ROOT, "..");
const SKILL_NAME_RE = /^[a-z][a-z0-9-]*$/;
const FRONTMATTER_NAME_RE = /^name:\s*["']?([a-z][a-z0-9-]*)["']?\s*$/m;

const USAGE = [
  "Usage: node scripts/check-skill-boundaries.mjs [ui-dir] [options]",
  "",
  "Check offline skill parity and ownership boundaries.",
  "Always compares hexu/skills with hexu-cli/skills.",
  "When ui-dir is given, also compares that UI skills tree with hexu-cli/ui-skills.",
  "",
  "Options:",
  "  --ui-dir <path>     UI checkout or skills directory",
  "  --cli-dir <path>    hexu-cli checkout (default: ../hexu-cli)",
  "  --json              Emit a JSON report",
  "  --self-test         Run offline self-tests in temporary directories",
  "  -h, --help          Show this help",
].join("\n");

function parseArgs(argv) {
  const opts = {
    uiDir: null,
    cliDir: join(WORKSPACE_ROOT, "hexu-cli"),
    json: false,
    selfTest: false,
    help: false,
    unknown: [],
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--json") opts.json = true;
    else if (arg === "--self-test") opts.selfTest = true;
    else if (arg === "-h" || arg === "--help") opts.help = true;
    else if (arg === "--ui-dir") opts.uiDir = argv[++i] ?? "";
    else if (arg === "--cli-dir") opts.cliDir = argv[++i] ?? "";
    else if (!arg.startsWith("-") && opts.uiDir == null) opts.uiDir = arg;
    else opts.unknown.push(arg);
  }
  return opts;
}

function skillFrontmatterName(text) {
  const match = text.match(FRONTMATTER_NAME_RE);
  return match ? match[1] : null;
}

function listSkillTree(root) {
  const errors = [];
  const files = new Map();
  const skills = new Set();
  if (!existsSync(root)) {
    errors.push(`missing directory: ${root}`);
    return { files, skills, errors };
  }
  const rootStat = lstatSync(root);
  if (rootStat.isSymbolicLink() || !rootStat.isDirectory()) {
    errors.push(`skills root must be a real directory: ${root}`);
    return { files, skills, errors };
  }

  const walk = (dir) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name);
      const rel = relative(root, path);
      const stat = lstatSync(path);
      if (stat.isSymbolicLink()) {
        errors.push(`symlink not allowed: ${rel}`);
        continue;
      }
      if (stat.isDirectory()) {
        walk(path);
        continue;
      }
      if (!stat.isFile()) {
        errors.push(`not a regular file: ${rel}`);
        continue;
      }
      files.set(rel, readFileSync(path));
    }
  };
  walk(root);

  for (const entry of readdirSync(root, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    if (!SKILL_NAME_RE.test(entry.name)) {
      errors.push(`invalid skill directory name: ${entry.name}`);
      continue;
    }
    const skillFile = join(root, entry.name, "SKILL.md");
    if (!existsSync(skillFile) || !lstatSync(skillFile).isFile()) {
      errors.push(`missing SKILL.md: ${entry.name}`);
      continue;
    }
    const name = skillFrontmatterName(readFileSync(skillFile, "utf8"));
    if (name !== entry.name) {
      errors.push(`SKILL.md name ${name ?? "(missing)"} does not match directory ${entry.name}`);
    }
    skills.add(entry.name);
  }
  return { files, skills, errors };
}

function skillFiles(tree) {
  const out = new Map();
  for (const [rel, bytes] of tree.files) {
    const top = rel.split(/[\\/]/)[0];
    if (tree.skills.has(top)) out.set(rel, bytes);
  }
  return out;
}

function compareSkillFiles(leftLabel, left, rightLabel, right) {
  const errors = [];
  const leftFiles = skillFiles(left);
  const rightFiles = skillFiles(right);
  for (const rel of leftFiles.keys()) {
    if (!rightFiles.has(rel)) errors.push(`${rightLabel} missing ${rel}`);
  }
  for (const rel of rightFiles.keys()) {
    if (!leftFiles.has(rel)) errors.push(`${leftLabel} missing ${rel}`);
  }
  for (const [rel, bytes] of leftFiles) {
    const other = rightFiles.get(rel);
    if (other && !bytes.equals(other)) {
      errors.push(`byte mismatch ${leftLabel}/${rel} vs ${rightLabel}/${rel}`);
    }
  }
  return errors;
}

function overlap(left, right) {
  return [...left].filter((name) => right.has(name)).sort();
}

export function checkSkillBoundaries(options = {}) {
  const hexuRoot = options.hexuRoot ?? HEXU_ROOT;
  const cliDir = resolve(options.cliDir ?? join(WORKSPACE_ROOT, "hexu-cli"));
  const uiDir = options.uiDir ? resolve(options.uiDir) : null;
  const errors = [];

  const hexuSkills = listSkillTree(join(hexuRoot, "skills"));
  const cliSkills = listSkillTree(join(cliDir, "skills"));
  const cliUiSkills = listSkillTree(join(cliDir, "ui-skills"));
  errors.push(...hexuSkills.errors.map((e) => `hexu/skills: ${e}`));
  errors.push(...cliSkills.errors.map((e) => `hexu-cli/skills: ${e}`));
  errors.push(...cliUiSkills.errors.map((e) => `hexu-cli/ui-skills: ${e}`));

  errors.push(
    ...compareSkillFiles("hexu/skills", hexuSkills, "hexu-cli/skills", cliSkills),
  );

  const cliUiOverlap = overlap(cliSkills.skills, cliUiSkills.skills);
  if (cliUiOverlap.length > 0) {
    errors.push(`CLI and UI skill names overlap: ${cliUiOverlap.join(", ")}`);
  }
  const hexuUiOverlap = overlap(hexuSkills.skills, cliUiSkills.skills);
  if (hexuUiOverlap.length > 0) {
    errors.push(`hexu/skills contains UI skill names: ${hexuUiOverlap.join(", ")}`);
  }

  let uiSkills = null;
  if (uiDir) {
    const uiSkillsRoot = existsSync(join(uiDir, "skills"))
      ? join(uiDir, "skills")
      : uiDir;
    uiSkills = listSkillTree(uiSkillsRoot);
    errors.push(...uiSkills.errors.map((e) => `ui skills: ${e}`));
    errors.push(
      ...compareSkillFiles("ui skills", uiSkills, "hexu-cli/ui-skills", cliUiSkills),
    );
    const uiCliOverlap = overlap(uiSkills.skills, cliSkills.skills);
    if (uiCliOverlap.length > 0) {
      errors.push(`UI skills contain CLI skill names: ${uiCliOverlap.join(", ")}`);
    }
    const uiHexuOverlap = overlap(uiSkills.skills, hexuSkills.skills);
    if (uiHexuOverlap.length > 0) {
      errors.push(`UI skills contain hexu skill names: ${uiHexuOverlap.join(", ")}`);
    }
  }

  return {
    ok: errors.length === 0,
    hexuSkills: [...hexuSkills.skills].sort(),
    cliSkills: [...cliSkills.skills].sort(),
    cliUiSkills: [...cliUiSkills.skills].sort(),
    uiSkills: uiSkills ? [...uiSkills.skills].sort() : null,
    errors,
  };
}

function writeSkill(root, name, body, extra = {}) {
  mkdirSync(join(root, name), { recursive: true });
  writeFileSync(join(root, name, "SKILL.md"), `---\nname: ${name}\ndescription: test\n---\n${body}\n`);
  for (const [rel, text] of Object.entries(extra)) {
    const path = join(root, name, rel);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, text);
  }
}

function runSelfTest() {
  const root = mkdtempSync(join(tmpdir(), "hexu-skill-boundaries-"));
  const hexuRoot = join(root, "hexu");
  const cliDir = join(root, "hexu-cli");
  const uiDir = join(root, "hexu-ui");
  try {
    mkdirSync(join(hexuRoot, "skills"), { recursive: true });
    mkdirSync(join(cliDir, "skills"), { recursive: true });
    mkdirSync(join(cliDir, "ui-skills"), { recursive: true });
    mkdirSync(join(uiDir, "skills"), { recursive: true });
    writeSkill(join(hexuRoot, "skills"), "hexu", "cli");
    writeSkill(join(cliDir, "skills"), "hexu", "cli");
    writeSkill(join(cliDir, "ui-skills"), "hexu-ui", "ui", {
      "scripts/preview.ts": "export {}\n",
    });
    writeSkill(join(uiDir, "skills"), "hexu-ui", "ui", {
      "scripts/preview.ts": "export {}\n",
    });
    writeFileSync(join(hexuRoot, "skills", "README.md"), "index\n");

    const pass = checkSkillBoundaries({ hexuRoot, cliDir, uiDir });
    if (!pass.ok) {
      throw new Error(`expected pass, got ${pass.errors.join("; ")}`);
    }

    writeSkill(join(cliDir, "skills"), "hexu", "drift");
    const drift = checkSkillBoundaries({ hexuRoot, cliDir, uiDir });
    if (drift.ok || !drift.errors.some((e) => e.includes("byte mismatch"))) {
      throw new Error("expected CLI skill byte mismatch");
    }
    writeSkill(join(cliDir, "skills"), "hexu", "cli");

    writeSkill(join(cliDir, "skills"), "hexu-ui", "leak");
    const leak = checkSkillBoundaries({ hexuRoot, cliDir, uiDir });
    if (leak.ok || !leak.errors.some((e) => e.includes("overlap") || e.includes("missing"))) {
      throw new Error("expected UI skill leaked into CLI skills");
    }
    rmSync(join(cliDir, "skills", "hexu-ui"), { recursive: true, force: true });

    writeFileSync(join(uiDir, "skills", "hexu-ui", "scripts", "preview.ts"), "changed\n");
    const uiDrift = checkSkillBoundaries({ hexuRoot, cliDir, uiDir });
    if (uiDrift.ok || !uiDrift.errors.some((e) => e.includes("byte mismatch"))) {
      throw new Error("expected UI skill byte mismatch");
    }

    const skipUi = checkSkillBoundaries({ hexuRoot, cliDir });
    if (!skipUi.ok) {
      throw new Error(`CLI-only check should pass, got ${skipUi.errors.join("; ")}`);
    }
    return { ok: true };
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

function main(argv) {
  const opts = parseArgs(argv);
  if (opts.help) {
    console.log(USAGE);
    return 0;
  }
  if (opts.unknown.length > 0 || opts.uiDir === "" || opts.cliDir === "") {
    console.error(USAGE);
    return 2;
  }
  if (opts.selfTest) {
    const result = runSelfTest();
    if (opts.json) console.log(JSON.stringify(result));
    else console.log("self-test passed");
    return 0;
  }
  const report = checkSkillBoundaries({
    cliDir: opts.cliDir,
    uiDir: opts.uiDir,
  });
  if (opts.json) {
    console.log(JSON.stringify(report, null, 2));
  } else if (report.ok) {
    const ui = report.uiSkills ? `, UI ${report.uiSkills.length}` : "";
    console.log(
      `skill boundaries ok: hexu ${report.hexuSkills.length}, cli ${report.cliSkills.length}${ui}`,
    );
  } else {
    for (const error of report.errors) console.error(error);
  }
  return report.ok ? 0 : 1;
}

if (process.argv[1] && resolve(process.argv[1]) === SCRIPT_PATH) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (err) {
    console.error(err instanceof Error ? err.message : String(err));
    process.exitCode = 1;
  }
}
