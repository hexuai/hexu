// Builds the GitHub Pages site into builds/site: `bun site/build.ts`, then `bun site/build.ts serve` to look at it.
//
// Pictures and guides are found by file name anywhere below docs/, so they can move between folders.
// The build checks guide links, pictures and benchmark sources, then links downloads from GitHub releases.
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, join, relative } from "node:path";
import { compareReleaseTags, isDaemonTag, isTpTag, isTpuiTag } from "../tp/updates.ts";
import { tour, type Chapter } from "./tour.ts";
import { demos, looks, slices, vibe, visualAskWidgets, type Demo } from "./scenes.ts";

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

const isUiAsset = (name: string) => name === "TurboPaseo.exe" ||
  (/^tpui-(linux|macos|windows)/.test(name) && !name.endsWith(".sha256"));
const isDaemonAsset = (name: string) => /^(paseo-tp|tp)-(linux|darwin|windows)/.test(name) && !name.endsWith(".sha256");

type Releases = { daemon: Release; ui: Release; tp: Release; cliReleases: Release[] };

export function selectLatestReleases(releases: Release[], fallbackLatest?: Release): Releases {
  const published = releases.filter((rel) => !rel.draft && !rel.prerelease);
  if (fallbackLatest && !fallbackLatest.draft && !fallbackLatest.prerelease) published.push(fallbackLatest);
  published.sort((a, b) => compareReleaseTags(b.tag_name, a.tag_name));
  const daemon = published.find((rel) => isDaemonTag(rel.tag_name) && rel.assets.some((a) => isDaemonAsset(a.name)));
  if (!daemon) throw new Error("No published daemon release found");
  const ui = published.find((rel) => (isTpuiTag(rel.tag_name) || isDaemonTag(rel.tag_name)) &&
    rel.assets.some((a) => isUiAsset(a.name))) ?? daemon;
  // The latest CLI tag may still be waiting for its macOS assets.
  const cliReleases = published.filter((rel) => isTpTag(rel.tag_name) &&
    rel.assets.some((a) => /^tp-(linux|darwin|windows)/.test(a.name) && !a.name.endsWith(".sha256")));
  return { daemon, ui, tp: cliReleases[0] ?? daemon, cliReleases };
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
  const file = [
    "README.md",
    "docs/README.md",
    "plugins/paseo-manager/README.md",
    "plugins/paseo-visual-ask/README.md",
    "plugins/sortie/README.md",
  ].includes(name) ? join(ROOT, name) : findDoc(name);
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
  const sizes = [640, 1000, 1800, width].filter((size, i, all) => size <= width && all.indexOf(size) === i);
  for (const size of sizes) {
    const output = join(OUT, `images/${name}-${size}.webp`);
    if (size === width && file.endsWith(".webp")) await Bun.write(output, data);
    else if (size === width) await Bun.write(output, await new Bun.Image(data).webp({ lossless: true }).bytes());
    else await Bun.write(output, await new Bun.Image(data).resize(size).webp({ quality: 94 }).bytes());
  }
  const url = (size: number) => `images/${name}-${size}.webp`;
  return { full: url(width), srcset: sizes.map((size) => `${url(size)} ${size}w`).join(", "), width, height };
}

/** Use `shot` for a full-size link, `frame` beneath interactive controls or `hero` for the first screen. */
async function shot(name: string, alt: string, sizes: string, link = true, eager = false): Promise<string> {
  const { full, srcset, width, height } = await picture(name);
  const image = `<img src="${full}" srcset="${srcset}" sizes="${sizes}" width="${width}" height="${height}" alt="${escapeHtml(alt)}"${eager ? "" : ' loading="lazy"'} decoding="async">`;
  return link ? `<a class="shot" href="${full}">${image}</a>` : image;
}

function checkDemo(name: string): asserts name is Demo {
  if (!Object.hasOwn(demos, name)) throw new Error(`Unknown demo: ${name}`);
  for (const ext of ["webm", "webp"]) {
    const path = `demos/${name}.${ext}`;
    if (!existsSync(join(import.meta.dir, path))) throw new Error(`Missing demo asset: ${path}`);
  }
}

const fullscreenIcon = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 4h6v2H6v4H4zm10 0h6v6h-2V6h-4zM4 14h2v4h4v2H4zm14 0h2v6h-6v-2h4z"/></svg>`;

export function demo(name: string, inTour = false) {
  checkDemo(name);
  const path = `demos/${name}`;
  const label = escapeHtml(demos[name]);
  const video = `<video width="2304" height="1504" muted playsinline loop loading="lazy" preload="none" poster="${path}.webp" data-src="${path}.webm" aria-label="${label}"></video>`;
  if (inTour) return video;
  return `<div class="demo">${video}
    <div class="controls">
      <button type="button" aria-label="Play demo" hidden><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 4v16l14-8z"/><path d="M5 4h5v16H5zm9 0h5v16h-5z"/></svg></button>
      <input type="range" min="0" max="1" step="any" value="0" aria-label="Seek. ${label}" disabled hidden>
      <a href="${path}.webm" aria-label="Open video. ${label}" title="Open full-size video">${fullscreenIcon}</a>
    </div>
  </div>`;
}

const STACKS = ["Node + Electron", "Node + TPUI", "Native + TPUI"];

/** One row of the medians table of README.md: a value for each of STACKS, and their unit. */
export function medians(readme: string, row: string, part = 0) {
  const line = readme.split("\n").find((text) => text.startsWith(`| ${row} |`));
  if (!line) throw new Error(`README.md has no medians for ${row}`);
  const cells = line.split("|").slice(2, 5).map((cell) => cell.trim());
  const unit = cells[0].split(" ").at(-1) ?? "";
  const values = cells.map((cell) => cell.replace(` ${unit}`, "").split(" / ")[part]);
  const numbers = values.map((value) => Number(value.replaceAll(",", "")));
  if (numbers.length !== 3 || numbers.some((n) => !(n > 0))) throw new Error(`Cannot read the medians for ${row}: ${line}`);
  return { values, numbers, unit };
}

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
      const { values, numbers, unit } = medians(readme, row, part);
      const rows = numbers.map((n, i) => {
        const width = ((100 * n) / Math.max(...numbers)).toFixed(1);
        const time = unit === "ms" ? ` data-ms="${n}"` : "";
        return `<tr${time}><th scope="row">${STACKS[i]}</th><td><svg class="bar" viewBox="0 0 100 1" preserveAspectRatio="none" aria-hidden="true"><rect width="${width}" height="1"/></svg></td><td class="value">${values[i]} ${unit}</td></tr>`;
      });
      const [before, , after] = numbers;
      const gain = unit === "ms" ? `${(before / after).toFixed(1)} times faster` : `${Math.round(100 - (100 * after) / before)}% less`;
      return `<table class="bars"><caption>${title} <span>${gain}</span></caption><tbody>${rows.join("")}</tbody></table>`;
    })
    .join("\n");
}

/** The median from launch to first frame in ms, as performance-tpui.md states it. */
export function firstFrame(guide: string): number {
  const ms = Number(guide.match(/The first frame is drawn ([\d.]+) ms after launch with the files in memory/)?.[1]);
  if (!(ms > 0)) throw new Error("performance-tpui.md no longer states the time to the first frame");
  return ms;
}

/** Average duration of an eye blink in ms, from https://bionumbers.hms.harvard.edu/bionumber.aspx?id=100706 */
const BLINK = [100, 400];

/** An eye blink and the start of TPUI as bars that grow at the same speed. */
export function race(start: number): string {
  const [shortest, longest] = BLINK;
  const row = (kind: string, ms: number, label: string, bars: number[], value: string) => `<tr class="${kind}" data-ms="${ms}"><th scope="row">${label}</th><td><svg class="bar" viewBox="0 0 100 1" preserveAspectRatio="none" aria-hidden="true"><g>${
    bars.map((bar) => `<rect width="${((100 * bar) / Math.max(longest, start)).toFixed(1)}" height="1"/>`).join("")}</g></svg></td><td class="value">${value} ms</td></tr>`;
  return `<table class="bars race"><tbody>${row("blink", longest, "Eye blink", [longest, shortest], BLINK.join("–"))}${row("tpui", start, "TPUI", [start], String(start))}</tbody></table>`;
}

/** Relative address of the bundled WebAssembly TPUI app, opened in simulated demo mode. */
export const WEB_APP = "app/?demo";

export const WEB_APP_FILES = ["index.html", "tpui_web.js", "tpui_web_bg.wasm"] as const;

export function tryInBrowser(url = WEB_APP): string {
  return url && `<a class="button second" href="${escapeHtml(url)}">Try in your browser</a>`;
}

export function findWebAppDir(root: string = ROOT, env: Record<string, string | undefined> = process.env): string | undefined {
  if (env.TPUI_WEB_DIR) return env.TPUI_WEB_DIR;
  for (const candidate of [join(root, "builds/tpui-web"), join(root, "native/tpui/web/dist")]) {
    if (WEB_APP_FILES.every((name) => existsSync(join(candidate, name)))) return candidate;
  }
  return undefined;
}

/** Copies the prebuilt TPUI Web (WASM) bundle into `<out>/app/`. */
export function copyWebApp(
  outDir: string = OUT,
  sourceDir?: string | null,
  {
    required = false,
    root = ROOT,
    env = process.env,
  }: {
    required?: boolean;
    root?: string;
    env?: Record<string, string | undefined>;
  } = {},
): boolean {
  const resolved = sourceDir === undefined ? findWebAppDir(root, env) : (sourceDir ?? undefined);
  if (!resolved) {
    if (required) throw new Error("Missing TPUI Web bundle. Run `make tpui-web` before building the site.");
    return false;
  }
  for (const name of WEB_APP_FILES) {
    const file = join(resolved, name);
    if (!existsSync(file)) throw new Error(`Missing TPUI Web asset: ${file}`);
  }
  const destDir = join(outDir, "app");
  mkdirSync(destDir, { recursive: true });
  for (const name of WEB_APP_FILES) {
    cpSync(join(resolved, name), join(destDir, name));
  }
  return true;
}

export function validateTour(chapters: Chapter[]) {
  if (!chapters.length) throw new Error("Empty tour");
  const chapterSlugs = new Set<string>();
  const stopSlugs = new Set<string>();
  const validateSlug = (slugs: Set<string>, slug: string) => {
    if (!/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(slug) || slugs.has(slug)) {
      throw new Error(`Invalid or duplicate tour slug: ${slug}`);
    }
    slugs.add(slug);
  };
  for (const chapter of chapters) {
    validateSlug(chapterSlugs, chapter.slug);
    if (!chapter.steps.length) throw new Error(`Empty chapter: ${chapter.label}`);
    docUrl(chapter.guide);
    for (const step of chapter.steps) {
      validateSlug(stopSlugs, step.slug);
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

export function renderTour(readme: string) {
  validateTour(tour);
  const total = tour.reduce((sum, { steps }) => sum + steps.length, 0);
  const chapters = tour.map(({ label, slug }) => `<button type="button" data-slug="${escapeHtml(slug)}">${escapeHtml(label)}</button>`);
  const stories = tour.map(({ title, summary, guide, steps }) => {
    const buttons = steps.map(step => {
      const theme = step.theme ? ` data-theme="${escapeHtml(step.theme)}"` : "";
      const clip = "demo" in step ? " data-demo" : "";
      const mode = "vibe" in step ? ` data-mode="${step.vibe}"` : "";
      return `<div class="step"><button type="button" data-seconds="${step.seconds}" data-slug="${escapeHtml(step.slug)}"${theme}${mode}${clip}>${escapeHtml(step.label)}</button>
        <button type="button" class="copy-stop" aria-label="Copy link to current tour stop" title="Copy link"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M10 13a4 4 0 0 0 5.7 0l4-4a4 4 0 0 0-5.7-5.7l-2 2M14 11a4 4 0 0 0-5.7 0l-4 4a4 4 0 0 0 5.7 5.7l2-2"/></svg><span></span></button></div>`;
    });
    return `<article class="chapter"><h3>${escapeHtml(title)}</h3><p>${escapeHtml(summary)}</p>
      <div class="steps">${buttons.join("")}</div>
      <a href="${docUrl(guide)}">Read the guide</a></article>`;
  });
  const views = tour.flatMap(({ steps }) => steps).flatMap((step, index) => {
    if ("vibe" in step) return [];
    let content: string;
    if ("shot" in step) content = `{{shot ${step.shot} | ${step.alt} | (min-width: 1200px) 800px, (min-width: 860px) 60vw, 94vw}}`;
    else if ("demo" in step) content = demo(step.demo, true);
    else if ("visualAsk" in step) content = renderVisualAsk(true);
    else content = `<div class="numbers">${benchmarks(readme, true)}
        <p>Linux VM medians. Shorter is better. <a href="#benchmarks">Test setup</a></p>
        <p>In a separate <a href="doc:performance-tpui.md#1-whole-frame-latency-retained-gpu-panels-paners">Linux frame test</a>, median UI CPU time was under 1 ms at load 9 to 13.</p></div>`;
    const flag = step.theme ? `<code>tpui --theme ${escapeHtml(step.theme)}</code>` : "";
    const kind = "shot" in step || "demo" in step ? "capture" : "visualAsk" in step ? "visual-ask" : "chart";
    return [`<div class="view" data-scene="${kind}"${step.theme ? ` data-look="${escapeHtml(step.theme)}"` : ""} data-view="${index}" hidden>${content}${flag}</div>`];
  });
  return `<p class="count"><span>Stop <b>1</b> of ${total}</span> <span class="clock"></span></p>
    <div class="chapters" role="group" aria-label="Chapters">${chapters.join("")}</div>
    <div class="player"><div class="stories">${stories.join("")}</div><div class="stage">${views.join("")}${vibe}</div></div>`;
}

const DOWNLOADS = [
  {
    system: "linux",
    files: [
      ["tpui-linux-x64", "TurboPaseo desktop UI"],
      ["tpui-linux-x64.AppImage", "TurboPaseo AppImage"],
      ["tpui-linux-x64.flatpak", "TurboPaseo Flatpak"],
      ["tp-linux-x64", "TurboPaseo CLI (tp)"],
      ["paseo-tp-linux-x64", "TurboPaseo daemon"],
    ],
    note: "Requires glibc 2.28 or newer, Vulkan or OpenGL, and Wayland or X11.",
  },
  {
    system: "macos",
    files: [
      ["tpui-macos.dmg", "TurboPaseo.app disk image for Apple silicon and Intel"],
      ["tp-darwin-arm64", "TurboPaseo CLI (tp) · Apple silicon"],
      ["tp-darwin-x64", "TurboPaseo CLI (tp) · Intel"],
      ["paseo-tp-darwin-arm64", "TurboPaseo daemon · Apple silicon"],
      ["paseo-tp-darwin-x64", "TurboPaseo daemon · Intel"],
    ],
    note: "Requires macOS 13 or newer. The app is not notarized. If the first launch fails, allow it in System Settings > Privacy & Security.",
  },
  {
    system: "windows",
    files: [
      ["tpui-windows-x64.exe", "TurboPaseo desktop UI"],
      ["tp-windows-x64.exe", "TurboPaseo CLI (tp)"],
      ["paseo-tp-windows-x64.exe", "TurboPaseo daemon"],
    ],
    note: "",
  },
];

function downloadAsset(release: Release, name: string) {
  const asset = release.assets.find((a) => a.name === name);
  if (!asset) return;
  if (!asset.browser_download_url.startsWith(`${GITHUB}/releases/download/`)) throw new Error(`Unexpected address of ${name}`);
  return { url: escapeHtml(asset.browser_download_url), size: (asset.size / 1e6).toFixed(1) };
}

function releaseLinks(release: Release) {
  const tag = escapeHtml(release.tag_name);
  const sums = downloadAsset(release, "SHA256SUMS")?.url;
  return `<small><a href="${GITHUB}/releases/tag/${tag}">${tag}</a>${sums ? ` · <a href="${sums}">SHA256SUMS</a>` : ""}</small>`;
}

function windowsDesktop(ui: Release) {
  return downloadAsset(ui, "TurboPaseo.exe") ? "TurboPaseo.exe" : "tpui-windows-x64.exe";
}

export function windowsDownload(ui: Release) {
  const name = windowsDesktop(ui);
  const url = downloadAsset(ui, name)?.url;
  return url ? `<a class="button" href="${url}">Download ${name}</a>`
    : `<a href="${GITHUB}/releases">Check releases for the Windows app</a>`;
}

/** Link each file to its own release and list missing files without a link. */
export function downloads(daemonRelease: Release, uiRelease: Release = daemonRelease, cliReleases: Release[] = []): string {
  const columns = DOWNLOADS.map(({ system, files, note }) => {
    const items = files.map(([file, label]) => {
      const source = file.startsWith("tpui-") ? uiRelease
        : file.startsWith("tp-") ? cliReleases.find((rel) => rel.assets.some((a) => a.name === file)) ?? daemonRelease
        : daemonRelease;
      const name = file === "tpui-windows-x64.exe" ? windowsDesktop(uiRelease) : file;
      const asset = downloadAsset(source, name);
      if (!asset) return `<li class="missing">${label}<small>${name} unavailable in ${escapeHtml(source.tag_name)}</small></li>`;
      const sum = downloadAsset(source, name + ".sha256")?.url;
      const chip = name.split("-darwin-")[1];
      const checksum = sum ? ` · <a href="${sum}" aria-label="SHA-256 for ${name}">SHA-256</a>` : "";
      return `<li${chip ? ` data-chip="${chip}"` : ""}>
        <strong>${label}</strong><small><a href="${asset.url}">${name}</a> · ${asset.size} MB${checksum}</small>
      </li>`;
    });
    return `<div class="files ${system}"><ul>${items.join("")}</ul>${note ? `<p>${escapeHtml(note)}</p>` : ""}</div>`;
  });
  const gap = uiRelease.assets.some((a) => isUiAsset(a.name)) ? ""
    : `<p>${escapeHtml(uiRelease.tag_name)} has no separate TPUI files. <a href="#source">Build from source</a>.</p>`;
  return gap + columns.join("");
}

/** The hero: the same window in several themes, each cut to its own strip. The first picture names the window. */
export function renderSlices(): string {
  const strips = slices.map(({ id, short }, i) => {
    const look = looks.find((look) => look.id === id);
    if (!look) throw new Error(`Unknown theme: ${id}`);
    const alt = i ? " " : "The same checkout conversation and its diff in three TPUI themes";
    return `<div class="slice ${id}">{{hero ${look.shot} |${alt}| (min-width: 62rem) 60vw, 150vw}}
      <div class="bar-of-system"><button type="button" aria-label="${look.name}" aria-pressed="false" disabled><span>${look.name}</span><span>${short}</span></button></div></div>`;
  });
  const cuts = slices.slice(1).map(({ id }, i) => {
    const [left, right] = [slices[i].id, id].map((id) => looks.find((look) => look.id === id)?.name);
    return `<div class="cut" role="separator" tabindex="0" aria-orientation="vertical" aria-label="Divider between ${left} and ${right}" data-needs-script hidden></div>`;
  });
  return [...strips, ...cuts].join("\n    ");
}

/** Renders the interactive Visual Ask 7-widget showcase with Liquid Glass, Dark, and Light theme previews. */
export function renderVisualAsk(compact = false): string {
  const widgetPreview = (id: string): string => {
    switch (id) {
      case "annotator":
        return `<svg class="va-svg" viewBox="0 0 240 132" role="img" aria-label="Screenshot annotator with bounding box, arrow, and numbered pin">
          <rect x="8" y="8" width="224" height="116" rx="8" class="va-surface"/>
          <rect x="18" y="20" width="96" height="12" rx="4" class="va-muted-bar"/>
          <rect x="18" y="42" width="106" height="66" rx="6" class="va-card-bar"/>
          <rect x="134" y="24" width="84" height="36" rx="6" class="va-accent-box"/>
          <path d="M98 76 C116 62, 126 52, 146 44" class="va-stroke-coral"/>
          <circle cx="176" cy="42" r="11" class="va-pin"/>
          <text x="176" y="46" text-anchor="middle" class="va-pin-text">1</text>
        </svg>`;
      case "nudger":
        return `<div class="va-mini-nudger" data-va-nudger>
          <div class="va-nudger-stage"><div class="va-nudger-card" data-va-card><strong>Order card</strong><span>18px pad · 12px r</span></div></div>
          <label class="va-slider-row"><span>Padding</span><input type="range" min="8" max="28" value="18" data-va-pad aria-label="Preview card padding"></label>
        </div>`;
      case "tradeoff":
        return `<div class="va-mini-pad" data-va-tradeoff>
          <svg class="va-svg va-pad-svg" viewBox="0 0 180 120" role="img" aria-label="2D tradeoff grid with draggable crosshair puck">
            <rect x="10" y="10" width="160" height="100" rx="8" class="va-surface"/>
            <line x1="90" y1="10" x2="90" y2="110" class="va-grid-line"/>
            <line x1="10" y1="60" x2="170" y2="60" class="va-grid-line"/>
            <line x1="120" y1="10" x2="120" y2="110" class="va-cross" data-va-cross-x/>
            <line x1="10" y1="36" x2="170" y2="36" class="va-cross" data-va-cross-y/>
            <circle cx="120" cy="36" r="7" class="va-puck" data-va-puck/>
          </svg>
          <span class="va-readout" data-va-xy>(0.68, 0.72)</span>
        </div>`;
      case "ab_picker":
        return `<div class="va-mini-swipe" data-va-swipe>
          <svg class="va-svg" viewBox="0 0 240 110" role="img" aria-label="Before and after swipe diff preview">
            <rect x="8" y="8" width="112" height="94" rx="6" class="va-surface" data-va-before/>
            <rect x="120" y="8" width="112" height="94" rx="6" class="va-accent-fill" data-va-after/>
            <line x1="120" y1="6" x2="120" y2="104" class="va-divider" data-va-divider/>
            <circle cx="120" cy="55" r="9" class="va-puck" data-va-knob/>
          </svg>
          <input type="range" min="15" max="85" value="50" data-va-split aria-label="Swipe diff divider">
        </div>`;
      case "sketchpad":
        return `<svg class="va-svg" viewBox="0 0 240 132" role="img" aria-label="Interactive flow sketchpad with nodes, curved wires, sticky note, and crossed out step">
          <rect x="8" y="8" width="224" height="116" rx="8" class="va-surface"/>
          <path d="M84 44 C104 44, 104 44, 124 44" class="va-wire"/>
          <path d="M188 44 C198 68, 178 86, 152 94" class="va-wire"/>
          <rect x="18" y="28" width="66" height="30" rx="6" class="va-node"/>
          <rect x="124" y="28" width="66" height="30" rx="6" class="va-node va-node-active"/>
          <rect x="82" y="80" width="70" height="28" rx="6" class="va-node va-node-crossed"/>
          <line x1="88" y1="84" x2="146" y2="104" class="va-stroke-coral"/>
          <rect x="124" y="10" width="58" height="14" rx="3" class="va-sticky"/>
        </svg>`;
      case "priority_board":
        return `<div class="va-mini-board" aria-label="Priority board columns Now, Next, and Skip">
          <div class="va-col"><strong>Do Now</strong><span>Fix WS race</span><span>TP3 tests</span></div>
          <div class="va-col"><strong>Next</strong><span>Glass blur</span></div>
          <div class="va-col"><strong>Skip</strong><span>Old shim</span></div>
        </div>`;
      default:
        return `<div class="va-mini-motion" data-va-motion>
          <svg class="va-svg" viewBox="0 0 240 100" role="img" aria-label="Cubic bezier easing curve with draggable control handles">
            <rect x="8" y="8" width="224" height="84" rx="8" class="va-surface"/>
            <path d="M32 78 C68 18, 96 18, 208 22" class="va-wire" data-va-curve/>
            <line x1="32" y1="78" x2="68" y2="18" class="va-grid-line"/>
            <line x1="208" y1="22" x2="96" y2="18" class="va-grid-line"/>
            <circle cx="68" cy="18" r="5" class="va-puck"/>
            <circle cx="96" cy="18" r="5" class="va-puck"/>
          </svg>
          <div class="va-motion-track"><span class="va-motion-dot" data-va-dot></span></div>
        </div>`;
    }
  };

  const cards = visualAskWidgets
    .map(
      (w, index) => `<article class="va-card" data-va-widget="${w.id}">
      <div class="va-card-head"><span class="va-num">${index + 1}</span><div><h3>${escapeHtml(w.name)}</h3><p class="va-sub">${escapeHtml(w.subtitle)}</p></div></div>
      <div class="va-preview">${widgetPreview(w.id)}</div>
      <p class="va-desc">${escapeHtml(w.summary)}</p>
      <code class="va-json">${escapeHtml(w.sample)}</code>
    </article>`,
    )
    .join("\n");

  const switcher = compact
    ? ""
    : `<div class="va-themes" role="group" aria-label="Preview Visual Ask theme" data-needs-script hidden>
        <button type="button" data-va-theme="glass" aria-pressed="true">Liquid Glass</button>
        <button type="button" data-va-theme="dark" aria-pressed="false">Dark</button>
        <button type="button" data-va-theme="light" aria-pressed="false">Light</button>
      </div>`;

  return `<div class="va-showcase va-theme-glass" data-va-root>${switcher}<div class="va-grid${compact ? " va-grid-compact" : ""}">${cards}</div></div>`;
}

/** Each theme as a desktop of its own system, with the picker as its taskbar. */
export function renderLooks(): string {
  const desks = looks.map(({ id, name, shot, alt, text }) => `<article class="look ${id}"><div class="wrap">
      <div class="dialog"><h3>${name}</h3><div class="body"><p>${text}</p>
        <div class="command"><pre><code>tpui --theme ${id}</code></pre></div></div></div>
      {{shot ${shot} | ${alt} | (min-width: 1000px) 800px, 92vw}}
    </div></article>`);
  const choices = looks.map(({ id, name }, i) =>
    `<label data-theme="${id}"><input type="radio" name="theme" value="${id}"${i ? "" : " checked"}>${name}</label>`);
  return `${desks.join("\n")}
    <fieldset class="taskbar"><legend>Theme</legend>${choices.join("")}</fieldset>`;
}

/** Tags from before the Windows Vista Aero, macOS Liquid Glass and Windows 2000 themes. */
const WITHOUT_THEMES = ["v0.23.0-tp-6", "v0.23.0-tp-7"];

/** Says that the themes need a build from source while the latest release lacks them. */
export function themeNote(release: Release): string {
  if (isTpuiTag(release.tag_name) && compareReleaseTags(release.tag_name, "tpui-v1.1.9") <= 0) {
    return `<p>Mac OS 9 Platinum is newer than ${escapeHtml(release.tag_name)}. <a href="#source">Build TPUI from source</a> to try it.</p>`;
  }
  if (!WITHOUT_THEMES.includes(release.tag_name)) return "";
  return `<p>They are newer than ${release.tag_name}, the latest release. To use them now, <a href="#source">build TPUI from source</a>.</p>`;
}

/** Numbers that index.html quotes, with the file that has to contain them. */
const QUOTED: [string, string][] = [
  ["README.md", "`43.25–43.31` ms native vs `436.7–438.8` ms Node"],
  ["README.md", "Node led concurrent `fetchAgents` and median `checkoutStatus`"],
  ["README.md", "3 alternating rounds, 1200×800 Xvfb with software rendering"],
  ["tpui.md", "27 themes + **Auto**"],
  ["tpui.md", "default 50 ms, 0 ms for instant start"],
  ["performance-network.md", "| Full session payload | 377,452 B | 7,842 B |"],
  ["performance.md", "| OpenTabs | 960 | 704/843/1,081 → 412/493/582 | 16/17/17 → 16/17/17 |"],
  ["performance-tpui.md", "PGO @ load 9-13: UI CPU med p50 `0.37-0.63`"],
  ["performance-tpui.md", "after 41.3 ms with the binary and the fonts read from disk"],
  ["performance-tpui.md", "503.7 / 1,132.3 MB"],
  ["performance-tpui.md", "98.2 / 379.7 MB"],
];

async function latestReleases(): Promise<Releases> {
  const token = process.env.GITHUB_TOKEN;
  const headers = { Accept: "application/vnd.github+json", ...(token ? { Authorization: `Bearer ${token}` } : {}) };
  const [listResponse, latestResponse] = await Promise.all([
    fetch(`https://api.github.com/repos/${REPO}/releases?per_page=100`, {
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

export async function build(daemonRelease: Release, uiRelease: Release = daemonRelease, cliReleases: Release[] = []): Promise<void> {
  const readme = readFileSync(join(ROOT, "README.md"), "utf8");
  for (const [name, text] of QUOTED) {
    const file = name === "README.md" ? join(ROOT, name) : findDoc(name);
    if (!file || !readFileSync(file, "utf8").includes(text)) throw new Error(`${name} no longer says "${text}". Update site/index.html`);
  }
  const versions = readme.match(/Paseo (v[\d.]+) vs TurboPaseo (v[\w.-]+), 4-core Linux VM/);
  if (!versions) throw new Error("README.md no longer names the measured versions");

  rmSync(OUT, { recursive: true, force: true });
  pictures.clear();
  mkdirSync(join(OUT, "images"), { recursive: true });
  cpSync(join(import.meta.dir, "assets"), join(OUT, "assets"), { recursive: true });
  cpSync(join(import.meta.dir, "demos"), join(OUT, "demos"), { recursive: true });
  cpSync(join(ROOT, "docs/research/daemon-atlas"), join(OUT, "architecture"), { recursive: true });
  copyBadges(OUT);
  if (!copyWebApp(OUT, undefined, { required: process.env.REQUIRE_WEB_APP === "1" })) {
    console.warn("Skipping builds/site/app (run `make tpui-web` to bundle the browser app)");
  }

  const ready = medians(readme, "UI ready and connected");
  const wholeMs = (stack: number) => `${Math.round(ready.numbers[stack]).toLocaleString("en-US")} ${ready.unit}`;

  let html = readFileSync(join(import.meta.dir, "index.html"), "utf8");
  html = html.replace("{{tour}}", () => renderTour(readme));
  html = html.replace("{{visual-ask}}", () => renderVisualAsk());
  html = html.replace("{{gallery}}", renderGallery);
  html = html.replace("{{slices}}", renderSlices);
  const start = firstFrame(readFileSync(findDoc("performance-tpui.md") ?? "", "utf8"));
  html = html.replace("{{race}}", () => race(start)).replaceAll("{{first-frame}}", `${Math.round(start)} ms`);
  html = html.replace("{{looks}}", renderLooks);
  html = await replaceAsync(html, /\{\{(shot|frame|hero) ([^|}]+)\|([^|}]+)\|([^|}]+)\}\}/g,
    (kind, name, alt, sizes) => shot(name, alt, sizes, kind === "shot", kind === "hero"));
  html = await replaceAsync(html, /\{\{poster ([^}]+)\}\}/g, async name => (await picture(name)).full);
  html = await replaceAsync(html, /\{\{demo ([^}]+)\}\}/g, name => demo(name));
  html = await replaceAsync(html, /"doc:([^"]+)"/g, (target) => `"${docUrl(target)}"`);
  html = html
    .replace("{{try-in-browser}}", () => tryInBrowser())
    .replace("{{fullscreen-icon}}", fullscreenIcon)
    .replace("{{benchmarks}}", () => benchmarks(readme))
    .replaceAll("{{ready-electron}}", () => wholeMs(0))
    .replaceAll("{{ready-tpui}}", () => wholeMs(2))
    .replace("{{downloads}}", () => downloads(daemonRelease, uiRelease, cliReleases))
    .replace("{{theme-note}}", () => themeNote(uiRelease))
    .replace("{{windows-download}}", () => windowsDownload(uiRelease))
    .replace("{{ui-release}}", () => releaseLinks(uiRelease))
    .replace("{{cli-release}}", () => releaseLinks(cliReleases[0] ?? daemonRelease))
    .replace("{{daemon-release}}", () => releaseLinks(daemonRelease))
    .replaceAll("{{measured-paseo}}", versions[1])
    .replaceAll("{{measured-tp}}", versions[2]);
  const left = html.match(/\{\{[^}]*\}\}|"doc:[^"]*"/);
  if (left) throw new Error(`index.html has an unknown placeholder: ${left[0]}`);
  writeFileSync(join(OUT, "index.html"), html);

  const logo = findDoc("logo.png");
  const card = findPicture("tpui-hero-dark");
  if (!logo || !card) throw new Error("docs/ has no logo.png or tpui-hero-dark");
  await Bun.write(join(OUT, "images/logo.png"), await new Bun.Image(await Bun.file(logo).arrayBuffer()).resize(192).png().bytes());
  await Bun.write(join(OUT, "images/card.jpg"), await new Bun.Image(await Bun.file(card).arrayBuffer()).resize(1200).jpeg({ quality: 85 }).bytes());
}

if (import.meta.main) {
  if (process.argv[2] === "serve") {
    const server = Bun.serve({
      hostname: "127.0.0.1",
      port: Number(process.env.PORT ?? 8080),
      async fetch(request) {
        // The path below which GitHub Pages serves the site.
        const url = new URL(request.url);
        if (!url.pathname.startsWith("/turbopaseo/")) return Response.redirect("/turbopaseo/");
        const rel = url.pathname.slice("/turbopaseo/".length);
        const target = !rel || rel.endsWith("/") ? `${rel}index.html` : rel;
        const file = Bun.file(join(OUT, target));
        if (await file.exists()) {
          const headers = target.endsWith(".wasm") ? { "Content-Type": "application/wasm" } : undefined;
          return new Response(file, { headers });
        }
        if (rel && !rel.endsWith("/") && existsSync(join(OUT, rel, "index.html"))) {
          return Response.redirect(`/turbopaseo/${rel}/${url.search}`);
        }
        return new Response("Not found", { status: 404 });
      },
    });
    console.log(`http://127.0.0.1:${server.port}/turbopaseo/`);
  } else {
    const { daemon, ui, cliReleases } = await latestReleases();
    await build(daemon, ui, cliReleases);
    console.log(`Built ${relative(process.cwd(), OUT)}`);
  }
}
