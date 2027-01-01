// Copies plugins/manager to the hexu-ui checkout, which builds it into the app.
//   bun scripts/sync-manager.ts [--check] [HEXU_UI_DIR]
// --check changes nothing and fails if the copy differs.
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";

const root = resolve(import.meta.dir, "..");

function files(folder: string): string[] {
  if (!existsSync(folder)) return [];
  return readdirSync(folder, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => relative(folder, join(entry.parentPath, entry.name)).replaceAll("\\", "/"));
}

/** The text of each file in the copy. The app has neither this repository's docs nor the gallery pictures. */
export function managerCopy(source = join(root, "plugins/manager")): Map<string, string> {
  const copy = new Map<string, string>();
  for (const name of files(source)) {
    if (name.startsWith("assets/")) continue;
    let text = readFileSync(join(source, name), "utf8");
    if (name === "README.md")
      text = text.replace(/!\[[^\]]*\]\(assets\/[^)]*\)\n\n?/g, "")
        .replaceAll("](../../", "](https://github.com/hexuai/hexu/blob/main/");
    if (name === "paseo-plugin.json") text = text.replace(/^ *"media": .*\n/m, "");
    copy.set(name, text);
  }
  return copy;
}

export function managerDrift(target: string, copy = managerCopy()): string[] {
  const present = new Set(files(target));
  const drift = [...present].filter((name) => !copy.has(name)).map((name) => "only in hexu-ui: " + name);
  for (const [name, text] of copy) {
    if (!present.has(name)) drift.push("missing in hexu-ui: " + name);
    else if (readFileSync(join(target, name), "utf8") !== text) drift.push("differs: " + name);
  }
  return drift.sort();
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  const check = args.includes("--check");
  const ui = args.find((arg) => arg !== "--check") ?? process.env.HEXU_UI_DIR ?? join(root, "../hexu-ui");
  const target = join(ui, "bundled-plugins/manager");
  if (!existsSync(target)) throw new Error("No hexu-ui checkout with bundled-plugins/manager at " + ui);
  const copy = managerCopy();
  const drift = managerDrift(target, copy);
  if (check && drift.length) {
    console.error("plugins/manager and hexu-ui/bundled-plugins/manager differ:\n  " + drift.join("\n  ")
      + "\nRun `bun scripts/sync-manager.ts` and open a hexu-ui pull request from a branch of the same name.");
    process.exit(1);
  }
  if (!check) {
    for (const name of files(target)) if (!copy.has(name)) rmSync(join(target, name));
    for (const [name, text] of copy) {
      mkdirSync(dirname(join(target, name)), { recursive: true });
      writeFileSync(join(target, name), text);
    }
  }
  console.log(check ? `${copy.size} Manager files are in sync` : `${drift.length} of ${copy.size} Manager files updated`);
}
