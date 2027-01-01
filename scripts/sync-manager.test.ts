import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { managerCopy, managerDrift } from "./sync-manager";

test("the Manager copy has no links or pictures of this repository, and every difference is found", () => {
  const copy = managerCopy();
  expect([...copy.keys()].some((name) => name.startsWith("assets/"))).toBe(false);
  expect(copy.get("README.md")).not.toContain("](../../");
  expect(copy.get("README.md")).not.toContain("](assets/");
  expect(JSON.parse(copy.get("paseo-plugin.json")!)).not.toHaveProperty("media");

  const target = mkdtempSync(join(tmpdir(), "manager-copy-"));
  try {
    for (const [name, text] of copy) {
      mkdirSync(dirname(join(target, name)), { recursive: true });
      writeFileSync(join(target, name), text);
    }
    expect(managerDrift(target, copy)).toEqual([]);
    writeFileSync(join(target, "shared/surface.ts"), "changed");
    writeFileSync(join(target, "extra.ts"), "");
    rmSync(join(target, "index.server.ts"));
    expect(managerDrift(target, copy)).toEqual([
      "differs: shared/surface.ts", "missing in hexu-ui: index.server.ts", "only in hexu-ui: extra.ts",
    ]);
  } finally {
    rmSync(target, { recursive: true, force: true });
  }
});
