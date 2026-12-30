import { expect, test } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { anchors, benchmarks, copyBadges, docUrl, downloads, themeNote, validateTour, type Release } from "./build.ts";
import { tour } from "./tour.ts";

test("every tour stop has a valid duration and every screenshot and guide heading exists", () => {
  validateTour(tour);
  expect(new Set(tour.map(chapter => chapter.label)).size).toBe(tour.length);
  for (const chapter of tour) {
    expect(chapter.guide).toMatch(/\.md#.+/);
    for (const step of chapter.steps) {
      if ("shot" in step) expect(step.alt.trim()).not.toBe("");
    }
  }
});

test("bad tour references and empty stops fail before publishing", () => {
  const chapter = tour[0];
  expect(() => validateTour([{ ...chapter, guide: "tpui.md#missing-tour-section" }])).toThrow("no heading");
  expect(() => validateTour([{ ...chapter, steps: [] }])).toThrow("Empty chapter");
  const step = { label: "Preview", seconds: 4, shot: "tpui-missing", alt: "Missing screenshot" };
  expect(() => validateTour([{ ...chapter, steps: [step] }])).toThrow("Missing screenshot");
  expect(() => validateTour([{ ...chapter, steps: [{ ...step, seconds: 0 }] }])).toThrow("Invalid timing");
});

const release = (...names: string[]): Release => ({
  tag_name: "v1.0.0",
  assets: names.map((name) => ({
    name,
    size: 5_000_000,
    browser_download_url: `https://github.com/maci0/turbopaseo/releases/download/v1.0.0/${name}`,
  })),
});

test("only files of the release get a link", () => {
  const html = downloads(release("tp-linux-x64"));
  expect(html).toContain('href="https://github.com/maci0/turbopaseo/releases/download/v1.0.0/tp-linux-x64"');
  expect(html).not.toContain("v1.0.0/tpui-macos.dmg");
  expect(html).toContain("v1.0.0 has no separate TPUI files");
});

test("a release with TPUI files offers them without the note", () => {
  const html = downloads(release("tpui-macos.dmg", "tpui-windows-x64.exe"));
  expect(html).toContain("v1.0.0/tpui-macos.dmg");
  expect(html).toContain("TurboPaseo.app disk image");
  expect(html).toContain("v1.0.0/tpui-windows-x64.exe");
  expect(html).not.toContain("has no separate TPUI files");
});

test("an address outside the repository is refused", () => {
  const bad = release("tp-linux-x64");
  bad.assets[0].browser_download_url = "https://example.com/tp-linux-x64";
  expect(() => downloads(bad)).toThrow("Unexpected address");
});

test("the themes are marked as unreleased only for releases without them", () => {
  expect(themeNote({ tag_name: "v0.23.0-tp-6", assets: [] })).toContain('href="#source"');
  expect(themeNote(release())).toBe("");
});

test("headings get the anchors of GitHub", () => {
  const found = anchors("# A `tp` & [link](x.md)\n## Same\n## Same\n```sh\n# comment\n```\n");
  expect([...found]).toEqual(["a-tp--link", "same", "same-1"]);
});

test("the quickstart and documentation index resolve to different READMEs", () => {
  expect(docUrl("README.md#quickstart")).toEndWith("/blob/main/README.md#quickstart");
  expect(docUrl("docs/README.md#using-tpui")).toEndWith("/blob/main/docs/README.md#using-tpui");
});

test("the documentation index links every page and local links resolve", () => {
  const root = resolve(import.meta.dir, "..");
  const index = join(root, "docs/README.md");
  const pages = [...new Bun.Glob("docs/**/*.md").scanSync({ cwd: root, absolute: true })];
  const indexed = new Set<string>();
  for (const page of [join(root, "README.md"), ...pages]) {
    const html = Bun.markdown.html(readFileSync(page, "utf8"));
    for (const [, url] of html.matchAll(/ (?:href|src|srcset)="([^"]+)"/g)) {
      if (/^(?:[a-z][a-z0-9+.-]*:|\/\/)/i.test(url)) continue;
      const [path, fragment] = url.split("#");
      const file = path ? resolve(dirname(page), decodeURIComponent(path.split("?")[0])) : page;
      const context = page + " links to " + url;
      expect(existsSync(file), context).toBe(true);
      if (fragment) expect(anchors(readFileSync(file, "utf8")), context).toContain(decodeURIComponent(fragment));
      if (page === index) indexed.add(file);
    }
  }
  for (const page of pages) {
    if (page !== index) expect(indexed, "Missing from docs/README.md").toContain(page);
  }
});

test("a missing guide or heading fails", () => {
  expect(docUrl("tpui.md#spydr")).toMatch(/\/blob\/main\/docs\/.*tpui\.md#spydr$/);
  expect(() => docUrl("tpui.md#no-such-heading")).toThrow("no heading");
  expect(() => docUrl("no-such-guide.md")).toThrow("docs/ has no");
});

test("bars show the medians of the table", () => {
  const table = `| Metric | Node + Electron | Node + TPUI | Native + TPUI |
| UI ready and connected | 1,000.0 ms | 500.0 ms | 100.0 ms |
| Cold start including daemon | 2,000.0 ms | 1,500.0 ms | 500.0 ms |
| Combined memory (RSS / PSS) | 900.0 / 800.0 MB | 700.0 / 400.0 MB | 300.0 / 200.0 MB |`;
  const html = benchmarks(table);
  expect(html).toContain("1,000.0 ms");
  expect(html).toContain('width="50.0"');
  expect(html).toContain("800.0 MB");
  expect(html).not.toContain("900.0");
  expect(() => benchmarks(table.replace("1,000.0 ms", "fast"))).toThrow("Cannot read");
});

test("copyBadges copies upstream-paseo-tests.json and validates endpoint JSON", () => {
  const outDir = mkdtempSync(join(tmpdir(), "turbopaseo-site-badges-"));
  const badDir = mkdtempSync(join(tmpdir(), "turbopaseo-site-bad-badges-"));
  try {
    const copied = copyBadges(outDir);
    expect(copied).toContain("upstream-paseo-tests.json");
    const badge = JSON.parse(readFileSync(join(outDir, "badges/upstream-paseo-tests.json"), "utf8"));
    expect(badge.schemaVersion).toBe(1);
    expect(badge.label).toBe("upstream Paseo tests");
    expect(badge.message).toMatch(/^\d+\/\d+ passing$/);
    expect(["brightgreen", "green", "yellowgreen", "yellow", "orange"]).toContain(badge.color);

    expect(() => copyBadges(outDir, badDir)).toThrow("Missing badge file");
    writeFileSync(join(badDir, "upstream-paseo-tests.json"), JSON.stringify({ schemaVersion: 2 }));
    expect(() => copyBadges(outDir, badDir)).toThrow("Invalid Shields.io endpoint JSON");
  } finally {
    rmSync(outDir, { recursive: true, force: true });
    rmSync(badDir, { recursive: true, force: true });
  }
});

test("porffor-port.md has the upstream Paseo test suite heading for the README badge", () => {
  expect(docUrl("porffor-port.md#upstream-paseo-test-suite")).toMatch(
    /\/blob\/main\/docs\/guides\/porffor-port\.md#upstream-paseo-test-suite$/,
  );
});
