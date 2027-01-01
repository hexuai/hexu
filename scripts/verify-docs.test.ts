import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { countWords, markdownAnchors, verifyDocs } from "./verify-docs.ts";

const REPO_ROOT = resolve(import.meta.dir, "..");

function makeFixtureRepo(files: Record<string, string>): string {
  const root = mkdtempSync(join(tmpdir(), "turbopaseo-verify-docs-"));
  for (const [rel, content] of Object.entries(files)) {
    const abs = join(root, rel);
    mkdirSync(dirname(abs), { recursive: true });
    writeFileSync(abs, content, "utf8");
  }
  return root;
}

function baseFixture(): Record<string, string> {
  return {
    "README.md": "# Repo\n\nSee [docs](docs/README.md#overview).\n",
    "AGENTS.md": "# Agents\n\nRead [docs/AGENTS.md](docs/AGENTS.md).\n",
    "docs/AGENTS.md": "# Docs standard\n\nFollow the tier taxonomy.\n",
    "docs/README.md": "# Docs\n\n## Overview\n\n- [standard](AGENTS.md)\n- [subsystems](subsystems/README.md)\n- [wire](subsystems/wire.md#intro)\n",
    "docs/subsystems/README.md": "# Subsystems\n\n- [wire](wire.md#custom-anchor)\n",
    "docs/subsystems/wire.md": "# Wire\n\n## Intro\n\n<a id=\"custom-anchor\"></a>\n\nDetails.\n",
    "scripts/doc-budgets.manifest.json": JSON.stringify({
      "AGENTS.md": { target: 50, ceiling: 60 },
      "docs/AGENTS.md": { target: 50, ceiling: 60 },
    }),
  };
}

test("current repository passes verifyDocs", () => {
  const audit = verifyDocs(REPO_ROOT);
  expect(audit.failures).toEqual([]);
  expect(audit.checkedFiles).toBeGreaterThan(20);
  expect(audit.budgetRows.length).toBeGreaterThanOrEqual(6);
});

test("countWords and markdownAnchors handle headings, code fences, and HTML ids", () => {
  expect(countWords("one  two\nthree\tfour")).toBe(4);
  const anchors = markdownAnchors("# Title\n\n```md\n# Not A Heading\n```\n\n<a id=\"explicit-id\"></a>\n## Repeat\n## Repeat\n");
  expect([...anchors]).toEqual(["title", "repeat", "repeat-1", "explicit-id"]);
});

test("valid minimal fixture passes without errors", () => {
  const root = makeFixtureRepo(baseFixture());
  try {
    expect(verifyDocs(root).failures).toEqual([]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("planted fault: broken relative link target fails", () => {
  const files = baseFixture();
  files["README.md"] += "\nSee [missing](docs/does-not-exist.md).\n";
  const root = makeFixtureRepo(files);
  try {
    const { failures } = verifyDocs(root);
    expect(failures.some((f) => f.includes("broken relative link") && f.includes("docs/does-not-exist.md"))).toBe(true);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("planted fault: broken heading anchor fails", () => {
  const files = baseFixture();
  files["README.md"] += "\nSee [bad anchor](docs/subsystems/wire.md#no-such-heading).\n";
  const root = makeFixtureRepo(files);
  try {
    const { failures } = verifyDocs(root);
    expect(failures.some((f) => f.includes("broken anchor") && f.includes("#no-such-heading"))).toBe(true);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("planted fault: line-number fragment (#L12 / #L10-L20) fails", () => {
  const files = baseFixture();
  files["README.md"] += "\nSee [line](docs/subsystems/wire.md#L1-L3).\n";
  const root = makeFixtureRepo(files);
  try {
    const { failures } = verifyDocs(root);
    expect(failures.some((f) => f.includes("disallowed source line reference"))).toBe(true);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("planted fault: page missing from docs/README.md fails", () => {
  const files = baseFixture();
  files["docs/orphan.md"] = "# Orphan\n";
  const root = makeFixtureRepo(files);
  try {
    const { failures } = verifyDocs(root);
    expect(failures.some((f) => f.includes("docs/README.md: missing index link to docs/orphan.md"))).toBe(true);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("planted fault: subsystem page missing from docs/subsystems/README.md fails", () => {
  const files = baseFixture();
  files["docs/subsystems/panes.md"] = "# Panes\n";
  files["docs/README.md"] += "- [panes](subsystems/panes.md)\n";
  const root = makeFixtureRepo(files);
  try {
    const { failures } = verifyDocs(root);
    expect(failures.some((f) => f.includes("docs/subsystems/README.md: missing index link to docs/subsystems/panes.md"))).toBe(true);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("planted fault: duplicate non-README basename under docs/ fails", () => {
  const files = baseFixture();
  files["docs/reference/wire.md"] = "# Duplicate wire\n";
  files["docs/README.md"] += "- [dup](reference/wire.md)\n";
  const root = makeFixtureRepo(files);
  try {
    const { failures } = verifyDocs(root);
    expect(failures.some((f) => f.includes('duplicate basename "wire.md"'))).toBe(true);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("planted fault: over-ceiling document and unbudgeted AGENTS.md both fail", () => {
  const files = baseFixture();
  files["AGENTS.md"] = `# Agents\n\n${"word ".repeat(80)}\n`;
  files["scripts/AGENTS.md"] = "# Scripts\n\nUnbudgeted.\n";
  const root = makeFixtureRepo(files);
  try {
    const { failures } = verifyDocs(root);
    expect(failures.some((f) => f.includes("AGENTS.md") && f.includes("exceeds ceiling"))).toBe(true);
    expect(failures.some((f) => f.includes("scripts/AGENTS.md") && f.includes("missing word-count budget"))).toBe(true);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
