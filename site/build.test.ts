import { expect, test } from "bun:test";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import {
  anchors,
  benchmarks,
  copyBadges,
  copyWebApp,
  demo,
  docUrl,
  downloads,
  findWebAppDir,
  windowsDownload,
  medians,
  firstFrame,
  race,
  renderLooks,
  renderSlices,
  renderTour,
  renderVisualAsk,
  selectLatestReleases,
  themeNote,
  tryInBrowser,
  validateTour,
  WEB_APP,
  WEB_APP_FILES,
  type Release,
} from "./build.ts";
import { detectSystem, macChip } from "./assets/install.js";
import { demos, looks, slices, visualAskWidgets } from "./scenes.ts";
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

test("every tour stop has a unique, rendered URL slug", () => {
  const slugs = tour.flatMap(chapter => chapter.steps.map(step => step.slug));
  expect(new Set(slugs).size).toBe(slugs.length);
  const html = renderTour(readFileSync(join(import.meta.dir, "../README.md"), "utf8"));
  for (const chapter of tour) {
    expect(html).toContain(`data-slug="${chapter.slug}"`);
    for (const step of chapter.steps) {
      expect(step.slug).toMatch(/^[a-z0-9]+(?:-[a-z0-9]+)*$/);
      expect(html).toContain(`data-seconds="${step.seconds}" data-slug="${step.slug}"`);
    }
  }
  expect(html).toContain('aria-label="Copy link to current tour stop"');
});

test("TPUI screenshots have enough resolution for the full-window tour", async () => {
  const dir = join(import.meta.dir, "../docs/images/screenshots");
  for (const file of readdirSync(dir).filter(file => /^tpui-.*\.(png|webp)$/.test(file))) {
    const data = await Bun.file(join(dir, file)).arrayBuffer();
    const { width, height } = await new Bun.Image(data).metadata();
    expect(width, file).toBeGreaterThanOrEqual(1920);
    expect(height, file).toBeGreaterThanOrEqual(1254);
  }
});

test("MicroVM Isolation links the showcase and tour to the smolvm setup guide", () => {
  const html = readFileSync(join(import.meta.dir, "index.html"), "utf8");
  const guide = "agent-microvms.md#keep-a-smolvm-machine";
  const card = html.match(/<article [^>]*id="microvm"[^>]*>[\s\S]*?<\/article>/)?.[0];
  const chapter = tour.find(chapter => chapter.label === "MicroVM Isolation");
  expect(card).toContain("{{demo microvm}}");
  expect(card).toContain("doc:" + guide);
  expect(chapter?.guide).toBe(guide);
  expect(chapter?.steps).toContainEqual(expect.objectContaining({ demo: "microvm" }));
});

test("the showcase and tour share HD video and poster pairs", async () => {
  const html = readFileSync(join(import.meta.dir, "index.html"), "utf8");
  const cards = [...html.matchAll(/\{\{demo ([\w-]+)\}\}/g)].map(match => match[1]);
  const clips = tour.flatMap(chapter => chapter.steps.flatMap(step => "demo" in step ? [step.demo] : []));
  const names = Object.keys(demos).sort();
  expect(names).toContain("hosts");
  expect(names).toContain("dictation");
  expect(names).toContain("zen");
  expect(names).toContain("microvm");
  expect(names).toContain("spydr");
  expect(names).toContain("triage");
  expect(names).toContain("quick-terminal");
  expect(names).toContain("past-chat");
  expect(names).toContain("tab-groups");
  expect(html).not.toContain("{{shot tpui-spydr");
  expect(cards.sort()).toEqual(names);
  expect(clips.sort()).toEqual(names);
  for (const name of names) {
    const path = join(import.meta.dir, "demos", name);
    const clip = demo(name, true);
    expect(clip).toContain('width="2304" height="1504"');
    expect(clip).toContain(`preload="none" poster="demos/${name}.webp" data-src="demos/${name}.webm"`);
    expect(clip).not.toContain(" src=");
    expect(demo(name)).toContain(clip);
    expect(demo(name)).toContain(`href="demos/${name}.webm"`);
    const video = Bun.file(path + ".webm");
    expect(video.size, name).toBeLessThan(3 * 1024 * 1024);
    expect(await video.slice(0, 4).bytes(), name).toEqual(Uint8Array.of(0x1a, 0x45, 0xdf, 0xa3));
    const image = await Bun.file(path + ".webp").arrayBuffer();
    expect(new TextDecoder().decode(image.slice(12, 16)), name).toBe("VP8L");
    const poster = await new Bun.Image(image).metadata();
    expect(poster.format, name).toBe("webp");
    expect([poster.width, poster.height], name).toEqual([2304, 1504]);
  }
});

test("every featured recording opens its chapter on a video", () => {
  const html = readFileSync(join(import.meta.dir, "index.html"), "utf8");
  const links = [...html.matchAll(/href="#tour\/([\w-]+)"/g)].map(match => match[1]);
  expect(links).toEqual(["themes", "spydr", "sortie", "resources", "native-speed"]);
  const recordings = links.map(slug => tour.find(chapter => chapter.slug === slug)?.steps[0]);
  expect(recordings.map(step => step && "demo" in step && step.demo)).toEqual([
    "themes", "spydr-timeline", "sortie", "resources", "frame-timing",
  ]);
});

test("the tour has 63 stops on one stage and no recording loads by itself", () => {
  const html = renderTour(readFileSync(join(import.meta.dir, "../README.md"), "utf8"));
  const steps = tour.flatMap(chapter => chapter.steps);
  expect(steps.length).toBe(63);
  expect(html).toContain(`Stop <b>1</b> of ${steps.length}`);
  expect(html.match(/data-seconds="/g)?.length).toBe(steps.length);
  expect(html.match(/class="stage"/g)?.length).toBe(1);
  // Vibe Mode shares one scene. Every other stop has a view with its number.
  const views = [...html.matchAll(/data-view="(\d+)" hidden>/g)].map(match => Number(match[1]));
  expect(views).toEqual(steps.flatMap((step, i) => "vibe" in step ? [] : [i]));
  expect(html).not.toMatch(/<video[^>]* src=/);
  expect(html).not.toContain("autoplay");
  expect(html).toContain('poster="{{poster tpui-vibe-full}}" data-src="demos/vibe.webm"');
});

test("Visual Ask highlights all 7 interactive widgets with Liquid Glass, Dark, Light, and reduced motion", () => {
  const html = readFileSync(join(import.meta.dir, "index.html"), "utf8");
  const css = readFileSync(join(import.meta.dir, "assets/style.css"), "utf8");
  expect(html).toContain('id="visual-ask"');
  expect(html).toContain("{{visual-ask}}");
  expect(html).toContain("doc:plugins/paseo-visual-ask/README.md#supported-widgets");
  expect(visualAskWidgets.length).toBe(7);

  const rendered = renderVisualAsk();
  for (const widget of visualAskWidgets) {
    expect(rendered).toContain(`data-va-widget="${widget.id}"`);
    expect(rendered).toContain(widget.name.replaceAll("&", "&amp;"));
  }
  expect(rendered).toContain('data-va-theme="glass"');
  expect(rendered).toContain('data-va-theme="dark"');
  expect(rendered).toContain('data-va-theme="light"');
  expect(css).toContain(".va-theme-glass");
  expect(css).toContain(".va-theme-dark");
  expect(css).toContain(".va-theme-light");
  expect(css).toContain("@media (prefers-reduced-motion: reduce)");
  const chapter = tour.find(c => c.slug === "visual-ask");
  expect(chapter?.guide).toBe("plugins/paseo-visual-ask/README.md#supported-widgets");
});

test("the advertised theme count follows the desktop picker, excluding Auto", () => {
  const source = readFileSync(join(import.meta.dir, "../native/tpui/src/theme.rs"), "utf8");
  const count = Number(source.match(/pub const ALL: \[Self; (\d+)\]/)?.[1]) - 1;
  const html = readFileSync(join(import.meta.dir, "index.html"), "utf8");
  expect(html).toContain(`<strong>${count} themes</strong>`);
  expect(html).toContain(`of the ${count} built-in themes`);
});

test("each theme has a real screenshot, its documented launch option and a place on the page", () => {
  const html = renderLooks();
  const css = readFileSync(join(import.meta.dir, "assets/style.css"), "utf8");
  const guide = readFileSync(join(import.meta.dir, "../docs/guides/tpui.md"), "utf8");
  expect(looks.map(look => look.name)).toEqual([
    "Mac OS 9 Platinum", "Windows Vista Aero", "macOS Liquid Glass", "Windows XP Luna", "Windows 2000", "Light", "Dark",
  ]);
  expect(html.match(/ checked>/g)?.length).toBe(1);
  for (const { id, shot } of looks) {
    expect(guide).toContain(`tpui --theme ${id}`);
    expect(tour.find(chapter => chapter.slug === "themes")?.steps).toContainEqual(expect.objectContaining({ theme: id, shot }));
    expect(html).toContain(`{{shot ${shot} | `);
    expect(html).toContain(`value="${id}"`);
    expect(css).toContain(`.desks:has([value="${id}"]:checked) .${id}`);
  }
});

test("the filter covers every feature, and controls that need a script start hidden", () => {
  const html = readFileSync(join(import.meta.dir, "index.html"), "utf8");
  const topics = [...html.matchAll(/<button type="button" data-topic="(\w*)"/g)].map(match => match[1]);
  const tiles = [...html.matchAll(/<article class="tile[^"]*" data-topic="(\w+)"/g)].map(match => match[1]);
  expect(tiles.length).toBe(html.match(/<article class="tile/g)?.length ?? 0);
  expect(new Set(tiles)).toEqual(new Set(topics.filter(Boolean)));
  for (const [tag] of html.matchAll(/<[^>]*data-needs-script[^>]*>/g)) expect(tag).toEndWith(" hidden>");
  expect(demo("manager")).toMatch(/<input type="range"[^>]* disabled hidden>/);
});

test("bad tour references and empty stops fail before publishing", () => {
  const chapter = tour[0];
  expect(() => validateTour([{ ...chapter, guide: "tpui.md#missing-tour-section" }])).toThrow("no heading");
  expect(() => validateTour([{ ...chapter, steps: [] }])).toThrow("Empty chapter");
  const step = { label: "Preview", seconds: 4, shot: "tpui-missing", alt: "Missing screenshot" };
  expect(() => validateTour([{ ...chapter, steps: [step] }])).toThrow("Missing screenshot");
  expect(() => validateTour([{ ...chapter, steps: [{ ...step, seconds: 0 }] }])).toThrow("Invalid timing");
});

const releaseWithTag = (
  tag_name: string,
  names: string[],
  opts: { draft?: boolean; prerelease?: boolean } = {},
): Release => ({
  tag_name,
  draft: opts.draft,
  prerelease: opts.prerelease,
  assets: names.map((name) => ({
    name,
    size: 5_000_000,
    browser_download_url: `https://github.com/maci0/turbopaseo/releases/download/${tag_name}/${name}`,
  })),
});

const release = (...names: string[]): Release => releaseWithTag("v1.0.0", names);

test("the OS selector defaults to Linux and keeps the shell installer on macOS", () => {
  const html = readFileSync(join(import.meta.dir, "index.html"), "utf8").split('id="install"')[1].split("</section>")[0];
  expect(html).toContain('role="radiogroup" aria-label="Operating system"');
  expect(html.match(/name="os" id="\w+"(?: checked)?/g)).toEqual([
    'name="os" id="linux" checked', 'name="os" id="macos"', 'name="os" id="windows"',
  ]);
  expect(html).toContain('class="unix"');
  expect(html).toContain("curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh");
  expect(html).toContain("{{windows-download}}");
  expect(html).toContain("Double-click");
  expect(html).not.toMatch(/rename it|powershell/i);
  expect(html).toContain("<h3>TurboPaseo</h3>");
  expect(html).toContain("Desktop UI");
  expect(html).toContain("<h3><code>tp</code></h3>");
  expect(html).toContain("tp term");
  expect(html).toContain("tp events");
  expect(html).toContain("<h3><code>paseo-tp</code></h3>");
  expect(html).toContain("Porffor-compiled version of Paseo");
});

test("platform hints detect desktop systems and leave the default alone when unknown", () => {
  expect(detectSystem({ platform: "Win32" })).toBe("windows");
  expect(detectSystem({ platform: "MacIntel" })).toBe("macos");
  expect(detectSystem({ userAgentData: { platform: "macOS" } })).toBe("macos");
  expect(detectSystem({ userAgent: "Mozilla/5.0 (X11; Linux x86_64)" })).toBe("linux");
  expect(detectSystem({ platform: "Linux armv8l", userAgentData: { platform: "Android" } })).toBeUndefined();
  expect(detectSystem({ platform: "Linux", userAgent: "Mozilla/5.0 (Linux; Android 14)" })).toBeUndefined();
  expect(detectSystem({ platform: "Unknown" })).toBeUndefined();
  expect(detectSystem({})).toBeUndefined();
  expect(macChip("arm", "MacIntel")).toBe("arm64");
  expect(macChip("x86", "MacIntel")).toBe("x64");
  expect(macChip(undefined, "MacARM64")).toBe("arm64");
  expect(macChip(undefined, "MacIntel")).toBeUndefined();
});

test("Windows button and direct links prefer TurboPaseo.exe and support older releases", () => {
  const daemon = releaseWithTag("v0.23.0-tp-12", ["paseo-tp-windows-x64.exe"]);
  const cli = releaseWithTag("tp-v1.0.0", ["tp-windows-x64.exe"]);
  for (const name of ["TurboPaseo.exe", "tpui-windows-x64.exe"]) {
    const ui = releaseWithTag("tpui-v1.0.0", [...new Set(["tpui-windows-x64.exe", name, name + ".sha256"])]);
    const html = downloads(daemon, ui, [cli]);
    expect(windowsDownload(ui)).toContain(`tpui-v1.0.0/${name}">Download ${name}</a>`);
    expect(html).toContain(`tpui-v1.0.0/${name}.sha256`);
    if (name === "TurboPaseo.exe") expect(html).not.toContain("tpui-windows-x64.exe");
    expect(html).toContain("TurboPaseo CLI (tp)");
    expect(html).toContain("tp-v1.0.0/tp-windows-x64.exe");
    expect(html).toContain("TurboPaseo daemon");
    expect(html).toContain("v0.23.0-tp-12/paseo-tp-windows-x64.exe");
    expect(html).not.toMatch(/rename it|powershell/i);
  }
  expect(windowsDownload(release())).not.toContain(".exe");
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

test("selects decoupled tpui-v* and v*-tp-* releases independently and links each asset to its release", () => {
  const list: Release[] = [
    releaseWithTag("tpui-v1.0.2", ["tpui-linux-x64.AppImage"], { draft: true }),
    releaseWithTag("tpui-v1.0.2-rc1", ["tpui-linux-x64.AppImage"], { prerelease: true }),
    releaseWithTag("tpui-v1.0.1", ["tpui-linux-x64", "tpui-linux-x64.AppImage", "tpui-windows-x64.exe", "tpui-macos.dmg"]),
    releaseWithTag("tpui-v1.0.0", ["tpui-linux-x64", "tpui-macos.dmg"]),
    releaseWithTag("v0.23.0-tp-12", [
      "tp-linux-x64",
      "tp-darwin-arm64",
      "tp-windows-x64.exe",
      "tpui-linux-x64",
      "tpui-macos.dmg",
    ]),
  ];
  const { daemon, ui } = selectLatestReleases(list);
  expect(daemon.tag_name).toBe("v0.23.0-tp-12");
  expect(ui.tag_name).toBe("tpui-v1.0.1");

  const html = downloads(daemon, ui);
  expect(html).toContain("releases/download/tpui-v1.0.1/tpui-linux-x64.AppImage");
  expect(html).toContain("releases/download/tpui-v1.0.1/tpui-windows-x64.exe");
  expect(html).toContain("releases/download/tpui-v1.0.1/tpui-macos.dmg");
  expect(html).toContain("releases/download/v0.23.0-tp-12/tp-linux-x64");
  expect(html).toContain("releases/download/v0.23.0-tp-12/tp-darwin-arm64");
  expect(html).toContain("releases/download/v0.23.0-tp-12/tp-windows-x64.exe");
  expect(html).not.toContain("has no separate TPUI files");

  // Falls back cleanly to the latest daemon release when no tpui-v* release exists yet.
  const legacy = selectLatestReleases([list[4]]);
  expect(legacy.daemon.tag_name).toBe("v0.23.0-tp-12");
  expect(legacy.ui.tag_name).toBe("v0.23.0-tp-12");
});

test("CLI links use the newest standalone release for each host without changing the daemon or UI", () => {
  const { daemon, ui, tp, cliReleases } = selectLatestReleases([
    releaseWithTag("tp-v1.0.0", ["tp-darwin-arm64", "tp-linux-x64"]),
    releaseWithTag("tp-v1.0.1", ["tp-linux-x64", "tp-windows-x64.exe"]),
    releaseWithTag("tp-v1.0.2", ["tp-linux-x64"], { draft: true }),
    releaseWithTag("tpui-v1.0.0", ["tpui-linux-x64"]),
  ], releaseWithTag("v0.23.2-tp-1", ["paseo-tp-linux-x64", "tp-linux-x64", "tp-darwin-x64"]));
  expect(tp.tag_name).toBe("tp-v1.0.1");
  const html = downloads(daemon, ui, cliReleases);
  expect(html).toContain("tp-v1.0.1/tp-linux-x64");
  expect(html).toContain("tp-v1.0.1/tp-windows-x64.exe");
  expect(html).toContain("tp-v1.0.0/tp-darwin-arm64");
  expect(html).toContain("v0.23.2-tp-1/tp-darwin-x64");
  expect(html).toContain("tpui-v1.0.0/tpui-linux-x64");
  expect(daemon.tag_name).toBe("v0.23.2-tp-1");
});

test("an address outside the repository is refused", () => {
  const bad = release("tp-linux-x64");
  bad.assets[0].browser_download_url = "https://example.com/tp-linux-x64";
  expect(() => downloads(bad)).toThrow("Unexpected address");
});

test("the themes are marked as unreleased only for releases without them", () => {
  expect(themeNote({ tag_name: "v0.23.0-tp-6", assets: [] })).toContain('href="#source"');
  expect(themeNote(release())).toBe("");
  expect(themeNote(releaseWithTag("tpui-v1.1.9", []))).toContain("Mac OS 9 Platinum");
  expect(themeNote(releaseWithTag("tpui-v1.1.10", []))).toBe("");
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

test("the browser button links to the bundled WASM app in demo mode", () => {
  expect(readFileSync(join(import.meta.dir, "index.html"), "utf8")).toContain("{{try-in-browser}}");
  expect(WEB_APP).toBe("app/?demo");
  expect(tryInBrowser()).toBe('<a class="button second" href="app/?demo">Try in your browser</a>');
  expect(tryInBrowser("")).toBe("");
  expect(tryInBrowser("try/?a=1&b=2")).toBe('<a class="button second" href="try/?a=1&amp;b=2">Try in your browser</a>');
});

test("copyWebApp copies the bundled WASM app and validates required assets", () => {
  const srcDir = mkdtempSync(join(tmpdir(), "turbopaseo-web-src-"));
  const outDir = mkdtempSync(join(tmpdir(), "turbopaseo-web-out-"));
  const emptyDir = mkdtempSync(join(tmpdir(), "turbopaseo-web-empty-"));
  try {
    expect(findWebAppDir(emptyDir, {})).toBeUndefined();
    expect(copyWebApp(outDir, null, { required: false })).toBe(false);
    expect(copyWebApp(outDir, undefined, { required: false, root: emptyDir, env: {} })).toBe(false);
    expect(() => copyWebApp(outDir, undefined, { required: true, root: emptyDir, env: {} })).toThrow("Missing TPUI Web bundle");

    writeFileSync(join(srcDir, "index.html"), "<!doctype html>");
    writeFileSync(join(srcDir, "tpui_web.js"), "export default function init() {}");
    expect(() => copyWebApp(outDir, srcDir)).toThrow("Missing TPUI Web asset");

    writeFileSync(join(srcDir, "tpui_web_bg.wasm"), new Uint8Array([0x00, 0x61, 0x73, 0x6d]));
    expect(findWebAppDir(emptyDir, { TPUI_WEB_DIR: srcDir })).toBe(srcDir);
    expect(copyWebApp(outDir, srcDir, { required: true })).toBe(true);
    for (const name of WEB_APP_FILES) {
      expect(existsSync(join(outDir, "app", name)), name).toBe(true);
    }
  } finally {
    rmSync(srcDir, { recursive: true, force: true });
    rmSync(outDir, { recursive: true, force: true });
    rmSync(emptyDir, { recursive: true, force: true });
  }
});

test("the race draws a blink and the measured start to one scale", () => {
  const start = firstFrame("The first frame is drawn 20.5 ms after launch with the files in memory (51.2 ms before)");
  const html = race(start);
  expect([...html.matchAll(/data-ms="([\d.]+)"/g)].map(match => match[1])).toEqual(["400", "20.5"]);
  expect([...html.matchAll(/<rect width="([\d.]+)"/g)].map(match => match[1])).toEqual(["100.0", "25.0", "5.1"]);
  expect(() => firstFrame("The first frame is fast")).toThrow("no longer states");
});

test("the hero strips name their themes and load captures of one size at once", async () => {
  const html = renderSlices();
  const css = readFileSync(join(import.meta.dir, "assets/style.css"), "utf8");
  expect(html.match(/class="cut"/g)?.length).toBe(slices.length - 1);
  for (const { id } of slices) {
    const look = looks.find(look => look.id === id)!;
    expect(html).toContain(`{{hero ${look.shot} |`);
    expect(html).toContain(`aria-label="${look.name}"`);
    expect(css).toContain(`.slice.${id} `);
    const capture = new Bun.Glob(`${look.shot}.*`).scanSync(join(import.meta.dir, "../docs/images/screenshots")).next().value!;
    const { width, height } = await new Bun.Image(await Bun.file(join(import.meta.dir, "../docs/images/screenshots", capture)).arrayBuffer()).metadata();
    expect([width, height], id).toEqual([2880, 1840]);
  }
});

test("bars show the medians of the table", () => {
  const table = `| Metric | Node + Electron | Node + TPUI | Native + TPUI |
| UI ready and connected | 1,000.0 ms | 500.0 ms | 100.0 ms |
| Cold start including daemon | 2,000.0 ms | 1,500.0 ms | 500.0 ms |
| Combined memory (RSS / PSS) | 900.0 / 800.0 MB | 700.0 / 400.0 MB | 300.0 / 200.0 MB |`;
  const html = benchmarks(table);
  expect(html).toContain("1,000.0 ms");
  expect(html).toContain('width="50.0"');
  expect(html).toContain('<tr data-ms="1000">');
  expect(html).toContain("10.0 times faster");
  expect(html).toContain("75% less");
  expect(medians(table, "UI ready and connected")).toEqual({ values: ["1,000.0", "500.0", "100.0"], numbers: [1000, 500, 100], unit: "ms" });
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
