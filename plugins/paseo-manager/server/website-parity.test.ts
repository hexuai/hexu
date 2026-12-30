import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { expect, test } from "bun:test";
import { demos, looks, vibe } from "../../../site/scenes";
import { UiBridge } from "./actions";
import { buildManagerAgentTools } from "./agent-tools";
import { ManagerStore } from "./store";

const root = resolve(import.meta.dir, "../../..");
const normalize = (s: string) => s.replace(/\s+/g, " ").trim();
const digest = (s: string) => createHash("sha256").update(normalize(s)).digest("hex").slice(0, 12);

test("every website section and scene has a current Manager coverage decision", () => {
  const html = readFileSync(join(root, "site/index.html"), "utf8");
  const main = html.match(/<main\b[^>]*>([\s\S]*)<\/main>/)?.[1] ?? "";
  const headings = [...main.matchAll(/<h([1-6])\b[^>]*>([\s\S]*?)<\/h\1>/g)];
  expect(headings.length).toBeGreaterThan(30);
  const features = new Map<string, string>();
  for (const [index, heading] of headings.entries()) {
    const title = normalize(heading[2]!.replace(/<[^>]*>/g, " "));
    expect(features.has(title), "Duplicate website section " + title).toBe(false);
    const start = index === 0 ? 0 : heading.index;
    features.set(title, digest(main.slice(start, headings[index + 1]?.index)));
  }
  for (const [name, description] of Object.entries(demos)) features.set("Demo " + name, digest(description));
  for (const look of looks) features.set("Theme " + look.id, digest(JSON.stringify(look)));
  features.set("Interactive Vibe scene", digest(vibe));

  const doc = readFileSync(join(root, "docs/reference/manager-website-parity.md"), "utf8");
  const rows = [...doc.matchAll(/^\| ([^|]+?) \| ([0-9a-f]{12}) \| ([^|]+?) \|$/gm)];
  const mapped = new Map(rows.map((row) => [row[1], row[2]]));
  expect(mapped.size).toBe(rows.length);
  expect([...mapped.keys()].sort()).toEqual([...features.keys()].sort());
  for (const [feature, fingerprint] of features)
    expect(mapped.get(feature), "Review the coverage decision for " + feature).toBe(fingerprint);

  const dir = mkdtempSync(join(tmpdir(), "manager-parity-"));
  try {
    const tools = new Map(buildManagerAgentTools({
      host: { id: "test", label: "Test" },
      store: new ManagerStore(dir),
      bridge: new UiBridge(),
    }).map((tool) => [tool.name, tool]));
    const decisions = new Map(rows.map((row) => [row[1], row[3]!]));
    for (const [, feature, , mapping] of rows) {
      const alias = mapping!.match(/^See \*\*(.+)\*\*\.$/)?.[1];
      if (alias) {
        const target = decisions.get(alias);
        expect(target, feature).toBeDefined();
        expect(target, feature).not.toStartWith("See **");
        continue;
      }
      const calls = [...mapping!.matchAll(/`(manager_\w+)(?: (\{[^\x60]+\}))?`/g)];
      expect(calls.length > 0 || mapping!.startsWith("Excluded. "), feature).toBe(true);
      for (const [, name, args] of calls) {
        const tool = tools.get(name!);
        expect(tool, feature).toBeDefined();
        if (args) expect(tool!.input.safeParse(JSON.parse(args)).success, feature + " " + args).toBe(true);
      }
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
