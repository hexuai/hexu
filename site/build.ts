// Builds the GitHub Pages site into builds/site: `bun site/build.ts`, then `bun site/build.ts serve` to look at it.
//
// Pictures and guides are found by file name anywhere below docs/, so they can move between folders.
// The build fails when a guide, heading or picture is missing. Benchmark numbers come from README.md
// and downloads from the latest GitHub release.
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, join, relative } from "node:path";
import { tour, type Chapter } from "./tour.ts";
import { demos, vibe, type Demo } from "./scenes.ts";

const REPO = "maci0/turbopaseo";
const GITHUB = `https://github.com/${REPO}`;
const ROOT = join(import.meta.dir, "..");
const OUT = join(ROOT, "builds/site");

export type Release = {
  tag_name: string;
  draft?: boolean;
  prerelease?: boolean;
  assets: { name: string; size: number; browser_download_url: string }[];
};

const isTpuiTag = (tag: string) => tag.startsWith("tpui-v");
const isUiAsset = (name: string) => /^tpui-(linux|macos|windows)/.test(name) && !name.endsWith(".sha256");
const isDaemonAsset = (name: string) => /^(paseo-tp|tp)-(linux|darwin|windows)/.test(name) && !name.endsWith(".sha256");

function compareReleaseTags(a: string, b: string): number {
  const trackA = isTpuiTag(a) ? 1 : 0;
  const trackB = isTpuiTag(b) ? 1 : 0;
  if (trackA !== trackB) return trackA - trackB;
  const nums = (tag: string) =>
    tag
      .split(/[^0-9]+/)
      .filter((part) => part.length > 0)
      .map(Number);
  const na = nums(a);
  const nb = nums(b);
  const len = Math.min(na.length, nb.length);
  for (let i = 0; i < len; i++) {
    if (na[i] !== nb[i]) return na[i] - nb[i];
  }
  return na.length - nb.length;
}

/** Picks the newest non-draft, non-prerelease daemon release (`v*-tp-*`) and UI release
 * (`tpui-v*` or `v*-tp-*`) independently from a GitHub releases list. */
export function selectLatestReleases(
  releases: Release[],
  fallbackLatest?: Release,
): { daemon: Release; ui: Release } {
  const published = releases.filter((rel) => !rel.draft && !rel.prerelease);
  let daemon: Release | undefined;
  let ui: Release | undefined;

  for (const rel of published) {
    if (!isTpuiTag(rel.tag_name) && rel.assets.some((a) => isDaemonAsset(a.name))) {
      if (!daemon || compareReleaseTags(rel.tag_name, daemon.tag_name) > 0) daemon = rel;
    }
    if (rel.assets.some((a) => isUiAsset(a.name))) {
      if (!ui || compareReleaseTags(rel.tag_name, ui.tag_name) > 0) ui = rel;
    }
  }

  const resolvedDaemon = daemon ?? fallbackLatest ?? published[0];
  if (!resolvedDaemon) throw new Error("No published GitHub release found");
  const resolvedUi = ui ?? resolvedDaemon;
  return { daemon: resolvedDaemon, ui: resolvedUi };
}

const escapeHtml = (text: string) =>
  text.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c] ?? c);

const docFiles = readdirSync(join(ROOT, "docs"), { recursive: true, withFileTypes: true })
  .filter((entry) => entry.isFile())
  .map((entry) => join(entry.parentPath, entry.name));

function findDoc(name: string): string | undefined {
  const found = docFiles.filter((file) => basename(file) === name);
  if (found.length > 1) throw new Error(`docs/ has more than one ${name}: ${found.join(", ")}`);
  return found[0];
}

/** The anchors GitHub gives to the headings of a Markdown file. */
export function anchors(markdown: string): Set<string> {
  const seen = new Set<string>();
  for (const [, heading] of markdown.replace(/^```.*?^```/gms, "").matchAll(/^#{1,6} +(.+)$/gm)) {
    const text = heading.replace(/\[([^\]]*)\]\([^)]*\)/g, "$1").trim().toLowerCase();
    const slug = text.replace(/[^\p{L}\p{N}\s_-]/gu, "").replace(/\s/g, "-");
    let unique = slug;
    for (let n = 1; seen.has(unique); n++) unique = `${slug}-${n}`;
    seen.add(unique);
  }
  return seen;
}

/** The GitHub address of `guide.md#heading`. Use docs/README.md for the index and README.md for the quickstart. */
export function docUrl(target: string): string {
  const [name, anchor] = target.split("#");
  const file = ["README.md", "docs/README.md", "plugins/paseo-manager/README.md"].includes(name) ? join(ROOT, name) : findDoc(name);
  if (!file) throw new Error(`docs/ has no ${name}`);
  if (anchor && !anchors(readFileSync(file, "utf8")).has(anchor)) throw new Error(`${name} has no heading #${anchor}`);
  return `${GITHUB}/blob/main/${relative(ROOT, file).replaceAll("\\", "/")}${anchor ? `#${anchor}` : ""}`;
}

function findPicture(name: string): string | undefined {
  return findDoc(`${name}.webp`) ?? findDoc(`${name}.png`);
}

// Multiple sections may request the same picture concurrently.
const pictures = new Map<string, ReturnType<typeof writePicture>>();
function picture(name: string) {
  if (!pictures.has(name)) pictures.set(name, writePicture(name));
  return pictures.get(name)!;
}

/** Writes the picture in full and smaller widths and returns what an `<img>` needs to choose one. */
async function writePicture(name: string): Promise<{ full: string; srcset: string; width: number; height: number }> {
  const file = findPicture(name);
  if (!file) throw new Error(`docs/ has no picture ${name}`);
  const data = await Bun.file(file).arrayBuffer();
  const { width, height } = await new Bun.Image(data).metadata();
  const sizes = [640, 1000, width].filter((size, i, all) => size <= width && all.indexOf(size) === i);
  for (const size of sizes) {
    await Bun.write(join(OUT, `images/${name}-${size}.webp`), await new Bun.Image(data).resize(size).webp({ quality: 84 }).bytes());
  }
  const url = (size: number) => `images/${name}-${size}.webp`;
  return { full: url(width), srcset: sizes.map((size) => `${url(size)} ${size}w`).join(", "), width, height };
}

/** Use `shot` for a full-size link or `frame` beneath interactive controls. */
async function shot(name: string, alt: string, sizes: string, link = true): Promise<string> {
  const { full, srcset, width, height } = await picture(name);
  const image = `<img src="${full}" srcset="${srcset}" sizes="${sizes}" width="${width}" height="${height}" alt="${escapeHtml(alt)}" loading="lazy" decoding="async">`;
  return link ? `<a class="shot" href="${full}">${image}</a>` : image;
}

function checkDemo(name: string): asserts name is Demo {
  if (!Object.hasOwn(demos, name)) throw new Error(`Unknown demo: ${name}`);
  for (const ext of ["webm", "webp"]) {
    const path = `demos/${name}.${ext}`;
    if (!existsSync(join(import.meta.dir, path))) throw new Error(`Missing demo asset: ${path}`);
  }
}

export function demo(name: string, inTour = false) {
  checkDemo(name);
  const path = `demos/${name}`;
  const label = escapeHtml(demos[name]);
  const video = `<video width="1152" height="752" muted playsinline loop preload="none" poster="${path}.webp" data-src="${path}.webm" aria-label="${label}"></video>`;
  if (inTour) return video;
  return `<div class="demo">${video}
    <div class="controls">
      <button type="button" aria-label="Play demo" hidden><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 4v16l14-8z"/><path d="M5 4h5v16H5zm9 0h5v16h-5z"/></svg></button>
      <progress value="0" max="1" aria-hidden="true"></progress>
      <a href="${path}.webm" aria-label="Open video. ${label}" title="Open full-size video"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 4h6v2H6v4H4zm10 0h6v6h-2V6h-4zM4 14h2v4h4v2H4zm14 0h2v6h-6v-2h4z"/></svg></a>
    </div>
  </div>`;
}

const STACKS = ["Node + Electron", "Node + TPUI", "Native + TPUI"];

/** The medians table of README.md as bar charts. */
export function benchmarks(readme: string, startupOnly = false): string {
  if (!readme.includes(`| Metric | ${STACKS.join(" | ")} |`)) throw new Error("The columns of the medians table in README.md changed");
  const metrics = [
    { row: "UI ready and connected", title: "UI ready and connected", part: 0 },
    { row: "Cold start including daemon", title: "Cold start including the daemon", part: 0 },
    { row: "Combined memory (RSS / PSS)", title: "Combined memory (PSS)", part: 1 },
  ];
  return metrics
    .filter(({ row }) => !startupOnly || row !== "Combined memory (RSS / PSS)")
    .map(({ row, title, part }) => {
      const line = readme.split("\n").find((text) => text.startsWith(`| ${row} |`));
      if (!line) throw new Error(`README.md has no medians for ${row}`);
      const cells = line.split("|").slice(2, 5).map((cell) => cell.trim());
      const unit = cells[0].split(" ").at(-1);
      const values = cells.map((cell) => cell.replace(` ${unit}`, "").split(" / ")[part]);
      const numbers = values.map((value) => Number(value.replaceAll(",", "")));
      if (numbers.length !== 3 || numbers.some((n) => !(n > 0))) throw new Error(`Cannot read the medians for ${row}: ${line}`);
      const rows = numbers.map((n, i) => {
        const width = ((100 * n) / Math.max(...numbers)).toFixed(1);
        return `<tr><th scope="row">${STACKS[i]}</th><td><svg class="bar" viewBox="0 0 100 1" preserveAspectRatio="none" aria-hidden="true"><rect width="${width}" height="1"/></svg></td><td class="value">${values[i]} ${unit}</td></tr>`;
      });
      return `<table class="bars"><caption>${title}</caption><tbody>${rows.join("")}</tbody></table>`;
    })
    .join("\n");
}

export function validateTour(chapters: Chapter[]) {
  if (!chapters.length) throw new Error("Empty tour");
  for (const chapter of chapters) {
    if (!chapter.steps.length) throw new Error(`Empty chapter: ${chapter.label}`);
    docUrl(chapter.guide);
    for (const step of chapter.steps) {
      if (!Number.isFinite(step.seconds) || step.seconds <= 0) throw new Error(`Invalid timing: ${step.label}`);
      if ("demo" in step) checkDemo(step.demo);
      if ("shot" in step && !findPicture(step.shot)) throw new Error(`Missing screenshot: ${step.shot}`);
    }
  }
}

function renderGallery() {
  return tour.flatMap(chapter => chapter.steps.flatMap(step => {
    if (!("shot" in step) || !step.gallery) return [];
    return [`<figure>{{shot ${step.shot} | ${step.alt} | (min-width: 704px) 590px, 94vw}}
      <figcaption><h3>${escapeHtml(step.label)}</h3></figcaption></figure>`];
  })).join("");
}

function renderTour(readme: string) {
  validateTour(tour);
  const pills = tour.map(({ label }) => `<button type="button">${escapeHtml(label)}</button>`);
  const chapters = tour.map(({ title, summary, guide, steps }) => {
    const buttons = steps.map(step => {
      const theme = step.theme ? ` data-theme="${escapeHtml(step.theme)}"` : "";
      const clip = "demo" in step ? " data-demo" : "";
      const mode = "vibe" in step ? ` data-mode="${step.vibe}"` : "";
      return `<button type="button" data-seconds="${step.seconds}"${theme}${mode}${clip}>${escapeHtml(step.label)}</button>`;
    });
    const views = steps.map((step, index) => {
      if ("vibe" in step) return "";
      let content: string;
      if ("shot" in step) content = `{{shot ${step.shot} | ${step.alt} | (min-width: 1200px) 800px, (min-width: 860px) 60vw, 94vw}}`;
      else if ("demo" in step) content = demo(step.demo, true);
      else content = `<div class="numbers">${benchmarks(readme, true)}
        <p>Linux VM medians. Shorter is better. <a href="#benchmarks">Test setup</a></p>
        <p>In a separate <a href="doc:performance-tpui.md#1-whole-frame-latency-retained-gpu-panels-paners">Linux frame test</a>, median UI CPU time was under 1 ms at load 9 to 13.</p></div>`;
      const flag = step.theme ? `<code>tpui --theme ${escapeHtml(step.theme)}</code>` : "";
      const kind = "shot" in step || "demo" in step ? "capture" : "chart";
      return `<div class="view" data-scene="${kind}"${step.theme ? ` data-look="${escapeHtml(step.theme)}"` : ""} data-view="${index}" hidden>${content}${flag}</div>`;
    });
    return `<article class="chapter" hidden>
      <div class="story"><h3>${escapeHtml(title)}</h3><p>${escapeHtml(summary)}</p>
      <div class="steps">${buttons.join("")}</div><a href="${docUrl(guide)}">Read the guide</a></div>
      <div class="stage">${views.join("")}${steps.some(step => "vibe" in step) ? vibe : ""}</div>
    </article>`;
  });
  return `<div class="chapters" role="group" aria-label="Chapters">${pills.join("")}</div>
    <div class="player">${chapters.join("")}</div>`;
}

const DOWNLOADS = [
  {
    system: "Linux x64",
    files: [
      ["tpui-linux-x64.AppImage", "TPUI AppImage"],
      ["tpui-linux-x64.flatpak", "TPUI Flatpak"],
      ["tpui-linux-x64", "TPUI program"],
      ["tp-linux-x64", "tp, installs the daemon and TPUI"],
    ],
    note: "TPUI needs glibc 2.28 or newer, Vulkan or OpenGL, and Wayland or X11.",
  },
  {
    system: "macOS",
    files: [
      ["tpui-macos.dmg", "TurboPaseo.app disk image, Apple silicon and Intel"],
      ["tp-darwin-arm64", "tp for Apple silicon"],
      ["tp-darwin-x64", "tp for Intel"],
    ],
    note: "TurboPaseo.app needs macOS 13 or newer. It is not notarized: allow it in System Settings, Privacy & Security after the first start fails.",
  },
  {
    system: "Windows x64",
    files: [
      ["tpui-windows-x64.exe", "Standalone TPUI executable (single file, no installer or DLLs)"],
      ["tp-windows-x64.exe", "tp, rename it to tp.exe and run tp install"],
    ],
    note: "TPUI needs Windows 10 or newer. Place the single .exe anywhere writable (including your Desktop) and double-click to run: no console window, no stray files, and automatic SHA-256 self-updates in place. It is not signed: choose More info, then Run anyway.",
  },
];

/** Links for the files in the latest daemon and TPUI releases. Missing files are named without a link. */
export function downloads(daemonRelease: Release, uiRelease: Release = daemonRelease): string {
  const daemonTag = escapeHtml(daemonRelease.tag_name);
  const uiTag = escapeHtml(uiRelease.tag_name);
  const columns = DOWNLOADS.map(({ system, files, note }) => {
    const items = files.map(([name, label]) => {
      const source = name.startsWith("tpui-") ? uiRelease : daemonRelease;
      const sourceTag = name.startsWith("tpui-") ? uiTag : daemonTag;
      const asset = source.assets.find((a) => a.name === name);
      if (!asset) return `<li class="missing"><span>${name}</span><small>${label}. Not in ${sourceTag}.</small></li>`;
      if (!asset.browser_download_url.startsWith(`${GITHUB}/releases/download/`)) throw new Error(`Unexpected address of ${name}`);
      return `<li><a href="${escapeHtml(asset.browser_download_url)}">${name}</a><small>${label}. ${(asset.size / 1e6).toFixed(1)} MB</small></li>`;
    });
    return `<div><h4>${system}</h4><ul>${items.join("")}</ul><p>${escapeHtml(note)}</p></div>`;
  });
  const alone = uiRelease.assets.some((a) => isUiAsset(a.name));
  const gap = alone
    ? ""
    : `<p class="gap">${uiTag} has no separate TPUI files. On Linux x64 the installer includes TPUI. On macOS and Windows, <a href="${docUrl("tpui.md#install-or-build")}">build it from source</a> or watch the <a href="${GITHUB}/releases">releases</a>.</p>`;
  return `${gap}<div class="systems">${columns.join("")}</div>`;
}

/** One of the glass themes. It says so while docs/ has no picture of it. */
async function glass(name: string, title: string, text: string): Promise<string> {
  const file = findPicture(`tpui-${name}`);
  const about = file
    ? `<p>${text}</p><p>Start it with <code>tpui --theme ${name}</code>.</p>`
    : `<p>This theme is in development. Its screenshot appears here when the theme is part of TPUI.</p>`;
  const image = file ? await shot(`tpui-${name}`, `TPUI in the ${title} theme`, "(min-width: 1000px) 780px, 94vw") : "";
  return `<article class="look ${name}${file ? "" : " pending"}"><div class="wrap"><div class="dialog"><h3>${title}</h3><div class="body">${about}</div></div>${image}</div></article>`;
}

/** Tags from before the Windows Vista Aero, macOS Liquid Glass and Windows 2000 themes. */
const WITHOUT_THEMES = ["v0.23.0-tp-6", "v0.23.0-tp-7"];

/** Says that the themes need a build from source while the latest release lacks them. */
export function themeNote(release: Release): string {
  if (!WITHOUT_THEMES.includes(release.tag_name)) return "";
  return `<p>They are newer than ${release.tag_name}, the latest release. To use them now, <a href="#source">build TPUI from source</a>.</p>`;
}

/** Numbers that index.html quotes, with the file that has to contain them. */
const QUOTED: [string, string][] = [
  ["README.md", "43.25–43.31 ms on native versus 436.7–438.8 ms on Node"],
  ["README.md", "Node handled more concurrent `fetchAgents` requests and had lower median `checkoutStatus` latency"],
  ["README.md", "Medians from three alternating rounds with a 1200×800 window and software rendering under Xvfb"],
  ["performance-tpui.md", "PGO @ load 9-13: UI CPU median p50 `0.37-0.63 ms`"],
  ["performance-tpui.md", "503.7 MB / 1,132.3 MB"],
  ["performance-tpui.md", "98.2 MB / 379.7 MB"],
];

async function latestReleases(): Promise<{ daemon: Release; ui: Release }> {
  const token = process.env.GITHUB_TOKEN;
  const headers = { Accept: "application/vnd.github+json", ...(token ? { Authorization: `Bearer ${token}` } : {}) };
  const [listResponse, latestResponse] = await Promise.all([
    fetch(`https://api.github.com/repos/${REPO}/releases?per_page=20`, {
      headers,
      signal: AbortSignal.timeout(20_000),
    }).catch(() => undefined),
    fetch(`https://api.github.com/repos/${REPO}/releases/latest`, {
      headers,
      signal: AbortSignal.timeout(20_000),
    }).catch(() => undefined),
  ]);
  const fallbackLatest = latestResponse?.ok ? ((await latestResponse.json()) as Release) : undefined;
  const list = listResponse?.ok ? ((await listResponse.json()) as Release[]) : [];
  if (list.length === 0 && !fallbackLatest) {
    throw new Error(
      `GitHub answered ${listResponse?.status ?? "network error"} for releases and ${latestResponse?.status ?? "network error"} for latest`,
    );
  }
  return selectLatestReleases(list, fallbackLatest);
}

async function replaceAsync(text: string, pattern: RegExp, make: (...groups: string[]) => string | Promise<string>) {
  const parts = await Promise.all([...text.matchAll(pattern)].map(([, ...groups]) => make(...groups.map((g) => g.trim()))));
  return text.replace(pattern, () => parts.shift() ?? "");
}

/** Copies docs/badges/*.json into `<out>/badges/` after checking Shields.io endpoint fields. */
export function copyBadges(outDir: string = OUT, badgesDir: string = join(ROOT, "docs/badges")): string[] {
  const required = join(badgesDir, "upstream-paseo-tests.json");
  if (!existsSync(required)) throw new Error(`Missing badge file: ${required}`);
  const files = readdirSync(badgesDir).filter((name) => name.endsWith(".json")).sort();
  const destDir = join(outDir, "badges");
  mkdirSync(destDir, { recursive: true });
  for (const name of files) {
    const src = join(badgesDir, name);
    const parsed = JSON.parse(readFileSync(src, "utf8")) as Record<string, unknown>;
    if (
      parsed.schemaVersion !== 1 ||
      typeof parsed.label !== "string" ||
      typeof parsed.message !== "string" ||
      typeof parsed.color !== "string"
    ) {
      throw new Error(`Invalid Shields.io endpoint JSON in ${src}`);
    }
    cpSync(src, join(destDir, name));
  }
  return files;
}

export async function build(daemonRelease: Release, uiRelease: Release = daemonRelease): Promise<void> {
  const readme = readFileSync(join(ROOT, "README.md"), "utf8");
  for (const [name, text] of QUOTED) {
    const file = name === "README.md" ? join(ROOT, name) : findDoc(name);
    if (!file || !readFileSync(file, "utf8").includes(text)) throw new Error(`${name} no longer says "${text}". Update site/index.html`);
  }
  const versions = readme.match(/Paseo (v[\d.]+) and TurboPaseo (v[\w.-]+) on a four-core Linux VM/);
  if (!versions) throw new Error("README.md no longer names the measured versions");

  rmSync(OUT, { recursive: true, force: true });
  pictures.clear();
  mkdirSync(join(OUT, "images"), { recursive: true });
  cpSync(join(import.meta.dir, "assets"), join(OUT, "assets"), { recursive: true });
  cpSync(join(import.meta.dir, "demos"), join(OUT, "demos"), { recursive: true });
  copyBadges(OUT);

  const releaseHeading =
    uiRelease.tag_name === daemonRelease.tag_name
      ? daemonRelease.tag_name
      : `TPUI ${uiRelease.tag_name} and daemon ${daemonRelease.tag_name}`;

  let html = readFileSync(join(import.meta.dir, "index.html"), "utf8");
  html = html.replace("{{tour}}", () => renderTour(readme));
  html = html.replace("{{gallery}}", renderGallery);
  html = await replaceAsync(html, /\{\{(shot|frame) ([^|}]+)\|([^|}]+)\|([^|}]+)\}\}/g,
    (kind, name, alt, sizes) => shot(name, alt, sizes, kind === "shot"));
  html = await replaceAsync(html, /\{\{glass ([^|}]+)\|([^|}]+)\|([^|}]+)\}\}/g, glass);
  html = await replaceAsync(html, /\{\{demo ([^}]+)\}\}/g, name => demo(name));
  html = await replaceAsync(html, /"doc:([^"]+)"/g, (target) => `"${docUrl(target)}"`);
  html = html
    .replace("{{benchmarks}}", () => benchmarks(readme))
    .replace("{{downloads}}", () => downloads(daemonRelease, uiRelease))
    .replace("{{theme-note}}", () => themeNote(uiRelease))
    .replaceAll("{{release}}", escapeHtml(releaseHeading))
    .replaceAll("{{measured-paseo}}", versions[1])
    .replaceAll("{{measured-tp}}", versions[2]);
  const left = html.match(/\{\{[^}]*\}\}|"doc:[^"]*"/);
  if (left) throw new Error(`index.html has an unknown placeholder: ${left[0]}`);
  writeFileSync(join(OUT, "index.html"), html);

  const logo = findDoc("logo.png");
  const card = findPicture("tpui-hero-dark");
  if (!logo || !card) throw new Error("docs/ has no logo.png or tpui-hero-dark");
  await Bun.write(join(OUT, "images/logo.png"), await new Bun.Image(await Bun.file(logo).arrayBuffer()).resize(96).png().bytes());
  await Bun.write(join(OUT, "images/card.jpg"), await new Bun.Image(await Bun.file(card).arrayBuffer()).resize(1200).jpeg({ quality: 85 }).bytes());
}

if (import.meta.main) {
  if (process.argv[2] === "serve") {
    const server = Bun.serve({
      hostname: "127.0.0.1",
      port: Number(process.env.PORT ?? 8080),
      async fetch(request) {
        // The path below which GitHub Pages serves the site.
        const path = new URL(request.url).pathname;
        if (!path.startsWith("/turbopaseo/")) return Response.redirect("/turbopaseo/");
        const file = Bun.file(join(OUT, path.slice("/turbopaseo/".length) || "index.html"));
        return (await file.exists()) ? new Response(file) : new Response("Not found", { status: 404 });
      },
    });
    console.log(`http://127.0.0.1:${server.port}/turbopaseo/`);
  } else {
    const { daemon, ui } = await latestReleases();
    await build(daemon, ui);
    console.log(`Built ${relative(process.cwd(), OUT)}`);
  }
}
