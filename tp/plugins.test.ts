import { afterEach, describe, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { parse } from "./cli.ts";
import {
  BUNDLED_MARKER,
  LEGACY_BUNDLED_STATE_FILE,
  SEEDED_STATE_FILE,
  detectDaybreakSession,
  detectSortieBinary,
  hasBundledPlugins,
  hasTurboPaseoPluginState,
  isUnmigratedExistingPaseoHome,
  syncBundledPlugins,
} from "./plugins.ts";
import { stageBundledPlugins } from "../scripts/stage-bundled-plugins.ts";

const tempRoots: string[] = [];

afterEach(() => {
  while (tempRoots.length > 0) {
    rmSync(tempRoots.pop()!, { recursive: true, force: true });
  }
});

function makeRoot(): string {
  const dir = mkdtempSync(join(tmpdir(), "tp-plugins-test-"));
  tempRoots.push(dir);
  return dir;
}

function writePlugin(
  parentDir: string,
  id: string,
  files: Record<string, string>,
  manifestExtra: Record<string, unknown> = {},
): string {
  const dir = join(parentDir, id);
  mkdirSync(dir, { recursive: true });
  writeFileSync(
    join(dir, "paseo-plugin.json"),
    `${JSON.stringify({ id, name: id, ...manifestExtra }, null, 2)}\n`,
  );
  for (const [rel, content] of Object.entries(files)) {
    const target = join(dir, rel);
    mkdirSync(join(target, ".."), { recursive: true });
    writeFileSync(target, content);
  }
  return dir;
}

describe("syncBundledPlugins", () => {
  test("optional controls only the initial default, even for eligible plugins", () => {
    const root = makeRoot();
    const releaseDir = join(root, "release");
    const bundled = join(releaseDir, "plugins");
    const paseoHome = join(root, "home");
    const config = join(paseoHome, "config.json");
    writePlugin(bundled, "sortie", {}, { optional: true });
    writePlugin(bundled, "normal", {}, { optional: false });
    writePlugin(bundled, "invalid", {}, { optional: "false" });
    writePlugin(bundled, ".hidden", {}, { id: "hidden" });
    writePlugin(bundled, ".other", {}, { id: "wrong", optional: true });
    const sync = (tag: string) => syncBundledPlugins({ releaseDir, paseoHome, tag, hasSortieBinary: () => true });
    expect(sync("v1").seeded).toEqual(["normal", "sortie"]);
    const saved = JSON.parse(readFileSync(config, "utf8"));
    expect(saved.plugins.sortie.enabled).toBe(false);
    expect(saved.plugins.normal.enabled).toBe(true);
    saved.plugins.sortie.enabled = true;
    writeFileSync(config, JSON.stringify(saved));
    sync("v2");
    expect(JSON.parse(readFileSync(config, "utf8")).plugins.sortie.enabled).toBe(true);
    delete saved.plugins.sortie;
    writeFileSync(config, JSON.stringify(saved));
    expect(sync("v3").skippedRemoved).toEqual(["sortie"]);
  });

  test("seeds all bundled plugins into a fresh PASEO_HOME with markers, state (0600) and config.json", () => {
    const root = makeRoot();
    const releaseDir = join(root, "release-v1");
    const bundledDir = join(releaseDir, "plugins");
    const paseoHome = join(root, "paseo-home");

    writePlugin(bundledDir, "sortie", {
      "index.server.ts": "export default { version: 1 };\n",
      "server/sortie.ts": "export const v = 1;\n",
    });
    writePlugin(bundledDir, "paseo-alias", {
      "index.server.ts": "export default { alias: 1 };\n",
      "assets/icon.png": "png-bytes",
    });

    const first = syncBundledPlugins({
      releaseDir,
      paseoHome,
      tag: "v0.23.0-tp-7",
      hasSortieBinary: () => true,
    });
    expect(first).toEqual({
      seeded: ["paseo-alias", "sortie"],
      updated: [],
      unchanged: [],
      skippedUser: [],
      skippedRemoved: [],
      warnings: [],
      changed: true,
    });

    for (const id of ["paseo-alias", "sortie"]) {
      const target = join(paseoHome, "plugins", id);
      expect(existsSync(join(target, "paseo-plugin.json"))).toBe(true);
      expect(existsSync(join(target, "index.server.ts"))).toBe(true);
      const marker = JSON.parse(readFileSync(join(target, BUNDLED_MARKER), "utf8"));
      expect(marker.version).toBe(1);
      expect(marker.id).toBe(id);
      expect(marker.tag).toBe("v0.23.0-tp-7");
      expect(typeof marker.digest).toBe("string");
      expect(marker.digest.length).toBe(64);
    }

    const statePath = join(paseoHome, "plugins", SEEDED_STATE_FILE);
    const state = JSON.parse(readFileSync(statePath, "utf8"));
    expect(state).toEqual({ version: 1, seeded: ["paseo-alias", "sortie"] });

    const configPath = join(paseoHome, "config.json");
    const config = JSON.parse(readFileSync(configPath, "utf8"));
    expect(config.version).toBe(1);
    expect(config.pluginsEnabled).toBe(true);
    expect(config.plugins["sortie"]).toEqual({
      source: "directory",
      path: resolve(join(paseoHome, "plugins", "sortie")),
      enabled: true,
    });
    expect(config.plugins["paseo-alias"]).toEqual({
      source: "directory",
      path: resolve(join(paseoHome, "plugins", "paseo-alias")),
      enabled: true,
    });
    expect(existsSync(join(paseoHome, "plugins", "sources.json"))).toBe(false);

    if (process.platform !== "win32") {
      expect(statSync(statePath).mode & 0o777).toBe(0o600);
      expect(statSync(configPath).mode & 0o777).toBe(0o600);
    }

    // Re-running on the same release is a clean idempotent no-op.
    const repeat = syncBundledPlugins({ releaseDir, paseoHome, tag: "v0.23.0-tp-7" });
    expect(repeat.changed).toBe(false);
    expect(repeat.unchanged).toEqual(["paseo-alias", "sortie"]);
    expect(repeat.seeded).toEqual([]);
    expect(repeat.updated).toEqual([]);
  });

  test("refreshes bundled plugins on a new release tag while preserving config flags", () => {
    const root = makeRoot();
    const releaseV1 = join(root, "release-v1");
    const releaseV2 = join(root, "release-v2");
    const paseoHome = join(root, "paseo-home");

    writePlugin(join(releaseV1, "plugins"), "paseo-yolo", {
      "index.server.ts": "export const ver = 1;\n",
      "server/old-only.ts": "export const old = true;\n",
    });
    syncBundledPlugins({ releaseDir: releaseV1, paseoHome, tag: "v0.23.0-tp-7" });

    // Simulate the user disabling paseo-yolo in config.json.
    const configPath = join(paseoHome, "config.json");
    const cfg = JSON.parse(readFileSync(configPath, "utf8"));
    cfg.plugins["paseo-yolo"].enabled = false;
    writeFileSync(configPath, `${JSON.stringify(cfg, null, 2)}\n`);

    writePlugin(join(releaseV2, "plugins"), "paseo-yolo", {
      "index.server.ts": "export const ver = 2;\n",
      "server/new-only.ts": "export const fresh = true;\n",
    });

    const res = syncBundledPlugins({ releaseDir: releaseV2, paseoHome, tag: "v0.23.0-tp-8" });
    expect(res.changed).toBe(true);
    expect(res.updated).toEqual(["paseo-yolo"]);
    expect(res.seeded).toEqual([]);

    const installedDir = join(paseoHome, "plugins", "paseo-yolo");
    expect(readFileSync(join(installedDir, "index.server.ts"), "utf8")).toBe("export const ver = 2;\n");
    expect(existsSync(join(installedDir, "server/old-only.ts"))).toBe(false);
    expect(existsSync(join(installedDir, "server/new-only.ts"))).toBe(true);

    const marker = JSON.parse(readFileSync(join(installedDir, BUNDLED_MARKER), "utf8"));
    expect(marker.tag).toBe("v0.23.0-tp-8");

    // User's disabled flag stays intact.
    const afterCfg = JSON.parse(readFileSync(configPath, "utf8"));
    expect(afterCfg.plugins["paseo-yolo"].enabled).toBe(false);
  });

  test("preserves existing user-installed plugins (unmarked dir, sources.json, and external config path)", () => {
    const root = makeRoot();
    const releaseDir = join(root, "release");
    const bundledDir = join(releaseDir, "plugins");
    const paseoHome = join(root, "paseo-home");
    const externalDir = join(root, "my-dev-checkout");

    writePlugin(bundledDir, "paseo-alias", { "index.server.ts": "bundled alias\n" });
    writePlugin(bundledDir, "paseo-cleanup", { "index.server.ts": "bundled cleanup\n" });
    writePlugin(bundledDir, "paseo-subscriptions", { "index.server.ts": "bundled subs\n" });
    writePlugin(bundledDir, "sortie", { "index.server.ts": "bundled sortie\n" });

    // 1. User-installed directory without .turbopaseo-bundled marker.
    const userAliasDir = join(paseoHome, "plugins", "paseo-alias");
    mkdirSync(userAliasDir, { recursive: true });
    writeFileSync(join(userAliasDir, "index.server.ts"), "custom user alias\n");

    // 2. Managed git plugin in sources.json (even if marker were somehow absent).
    writeFileSync(
      join(paseoHome, "plugins", "sources.json"),
      `${JSON.stringify({ "paseo-cleanup": { kind: "git", remote: "https://github.com/maci0/paseo-cleanup.git" } })}\n`,
    );

    // 3. External directory plugin configured in config.json (no dir under paseoHome/plugins).
    mkdirSync(externalDir, { recursive: true });
    writeFileSync(join(externalDir, "index.server.ts"), "external checkout\n");
    writeFileSync(
      join(paseoHome, "config.json"),
      `${JSON.stringify(
        {
          version: 1,
          pluginsEnabled: false,
          plugins: {
            "paseo-subscriptions": {
              source: "directory",
              path: externalDir,
              enabled: true,
            },
          },
        },
        null,
        2,
      )}\n`,
    );

    const res = syncBundledPlugins({ releaseDir, paseoHome, tag: "v0.23.0-tp-7" });
    expect(res.seeded).toEqual(["sortie"]);
    expect(res.skippedUser).toEqual(["paseo-alias", "paseo-cleanup", "paseo-subscriptions"]);
    expect(res.changed).toBe(true);

    // User files untouched.
    expect(readFileSync(join(userAliasDir, "index.server.ts"), "utf8")).toBe("custom user alias\n");
    expect(existsSync(join(userAliasDir, BUNDLED_MARKER))).toBe(false);
    expect(existsSync(join(paseoHome, "plugins", "paseo-cleanup"))).toBe(false);
    expect(existsSync(join(paseoHome, "plugins", "paseo-subscriptions"))).toBe(false);

    // Existing config entries and explicit pluginsEnabled: false preserved.
    const cfg = JSON.parse(readFileSync(join(paseoHome, "config.json"), "utf8"));
    expect(cfg.pluginsEnabled).toBe(false);
    expect(cfg.plugins["paseo-subscriptions"].path).toBe(externalDir);
    expect(cfg.plugins["sortie"].path).toBe(resolve(join(paseoHome, "plugins", "sortie")));

    // Only actually seeded plugin recorded in state.
    const state = JSON.parse(readFileSync(join(paseoHome, "plugins", SEEDED_STATE_FILE), "utf8"));
    expect(state.seeded).toEqual(["sortie"]);
  });

  test("respects user deletion of previously seeded plugins (directory delete or config removal)", () => {
    const root = makeRoot();
    const releaseV1 = join(root, "release-v1");
    const releaseV2 = join(root, "release-v2");
    const paseoHome = join(root, "paseo-home");

    for (const rel of [releaseV1, releaseV2]) {
      const ver = rel === releaseV1 ? "1" : "2";
      writePlugin(join(rel, "plugins"), "paseo-alias", { "index.server.ts": `alias ${ver}\n` });
      writePlugin(join(rel, "plugins"), "paseo-daybreak", { "index.server.ts": `daybreak ${ver}\n` });
      writePlugin(join(rel, "plugins"), "sortie", { "index.server.ts": `sortie ${ver}\n` });
    }

    syncBundledPlugins({ releaseDir: releaseV1, paseoHome, tag: "v0.23.0-tp-7" });

    // User deletes paseo-alias directory directly.
    rmSync(join(paseoHome, "plugins", "paseo-alias"), { recursive: true, force: true });

    // User removes paseo-daybreak via Paseo (`paseo plugin remove`), which removes it from config.json.
    const configPath = join(paseoHome, "config.json");
    const cfg = JSON.parse(readFileSync(configPath, "utf8"));
    delete cfg.plugins["paseo-daybreak"];
    writeFileSync(configPath, `${JSON.stringify(cfg, null, 2)}\n`);

    const res = syncBundledPlugins({ releaseDir: releaseV2, paseoHome, tag: "v0.23.0-tp-8" });
    expect(res.seeded).toEqual([]);
    expect(res.updated).toEqual(["sortie"]);
    expect(res.skippedRemoved).toEqual(["paseo-alias", "paseo-daybreak"]);

    expect(existsSync(join(paseoHome, "plugins", "paseo-alias"))).toBe(false);
    expect(readFileSync(join(paseoHome, "plugins", "sortie", "index.server.ts"), "utf8")).toBe("sortie 2\n");

    const afterCfg = JSON.parse(readFileSync(configPath, "utf8"));
    expect(afterCfg.plugins["paseo-daybreak"]).toBeUndefined();
  });

  test("cleanly no-ops when bundled plugins directory is absent", () => {
    const root = makeRoot();
    const releaseDir = join(root, "older-release");
    const paseoHome = join(root, "paseo-home");
    mkdirSync(releaseDir, { recursive: true });

    const res = syncBundledPlugins({ releaseDir, paseoHome, tag: "v0.23.0-tp-6" });
    expect(res).toEqual({
      seeded: [],
      updated: [],
      unchanged: [],
      skippedUser: [],
      skippedRemoved: [],
      warnings: [],
      changed: false,
    });
    expect(existsSync(paseoHome)).toBe(false);
  });
});

describe("stageBundledPlugins", () => {
  test("copies runtime plugin files and icons while stripping git metadata, tests, lockfiles and symlinks", () => {
    const root = makeRoot();
    const src = join(root, "src-plugins");
    const dest = join(root, "dest-plugins");

    const pluginDir = writePlugin(
      src,
      "demo-plugin",
      {
        "index.server.ts": "export default {};\n",
        "index.client.tsx": "export default {};\n",
        "server/main.ts": "export const ok = true;\n",
        "server/main.test.ts": "test('skip', () => {});\n",
        "server/testing/helper.test-support.ts": "export {};\n",
        "tests/unit.test.ts": "test('skip', () => {});\n",
        "assets/icon.png": "icon-bytes",
        "assets/screenshot.png": "huge-screenshot",
        "docs/icon.icns": "mac-icon",
        "bun.lock": "lockfile",
        ".git": "gitdir: ../.git/modules/plugins/demo-plugin\n",
        "node_modules/foo/index.js": "module.exports = {};\n",
        "LICENSE": "MIT\n",
        "OVERVIEW.md": "# Demo\n",
      },
      { icon: "assets/icon.png", media: ["assets/screenshot.png"] },
    );
    writeFileSync(join(pluginDir, "AGENTS.md"), "agent notes\n");
    if (process.platform !== "win32") {
      symlinkSync("AGENTS.md", join(pluginDir, "CLAUDE.md"));
    }

    const staged = stageBundledPlugins(src, dest);
    expect(staged).toEqual(["demo-plugin"]);

    const out = join(dest, "demo-plugin");
    expect(existsSync(join(out, "paseo-plugin.json"))).toBe(true);
    expect(existsSync(join(out, "index.server.ts"))).toBe(true);
    expect(existsSync(join(out, "index.client.tsx"))).toBe(true);
    expect(existsSync(join(out, "server/main.ts"))).toBe(true);
    expect(existsSync(join(out, "assets/icon.png"))).toBe(true);
    expect(existsSync(join(out, "LICENSE"))).toBe(true);
    expect(existsSync(join(out, "OVERVIEW.md"))).toBe(true);

    expect(existsSync(join(out, "server/main.test.ts"))).toBe(false);
    expect(existsSync(join(out, "server/testing"))).toBe(false);
    expect(existsSync(join(out, "tests"))).toBe(false);
    expect(existsSync(join(out, "assets/screenshot.png"))).toBe(false);
    expect(existsSync(join(out, "docs"))).toBe(false);
    expect(existsSync(join(out, "bun.lock"))).toBe(false);
    expect(existsSync(join(out, ".git"))).toBe(false);
    expect(existsSync(join(out, "node_modules"))).toBe(false);
    expect(existsSync(join(out, "CLAUDE.md"))).toBe(false);
  });

  test("rejects overlapping staging paths before removing any files", () => {
    const root = makeRoot();
    const src = join(root, "src");
    writePlugin(src, "demo", { "index.server.ts": "keep" });
    for (const dest of [src, root, join(src, "nested")]) {
      expect(() => stageBundledPlugins(src, dest)).toThrow("overlap");
    }
    if (process.platform !== "win32") {
      const link = join(root, "link");
      symlinkSync(src, link);
      expect(() => stageBundledPlugins(src, join(link, "out"))).toThrow("overlap");
    }
    expect(readFileSync(join(src, "demo/index.server.ts"), "utf8")).toBe("keep");
  });

  test("preserves a mobile-only client and both entries of a dual-client package", () => {
    const root = makeRoot();
    const src = join(root, "src");
    const dest = join(root, "dest");
    const requirements = { paseo: ">=0.23.0", app: ">=0.22.4" };
    writePlugin(src, "mobile", { "index.client.ts": "mobile" }, { requirements });
    writePlugin(src, "dual", { "index.client.tsx": "mobile", "index.tpui.tsx": "desktop" });
    expect(stageBundledPlugins(src, dest)).toEqual(["dual", "mobile"]);
    expect(JSON.parse(readFileSync(join(dest, "mobile/paseo-plugin.json"), "utf8")).requirements).toEqual(requirements);
    expect(readFileSync(join(dest, "mobile/index.client.ts"), "utf8")).toBe("mobile");
    expect(readFileSync(join(dest, "dual/index.client.tsx"), "utf8")).toBe("mobile");
    expect(readFileSync(join(dest, "dual/index.tpui.tsx"), "utf8")).toBe("desktop");
  });

  test("rejects malformed manifest extensions and missing Paseo entry points", () => {
    const root = makeRoot();
    const src = join(root, "src");
    const stage = () => stageBundledPlugins(src, join(root, "dest"));
    writePlugin(src, "demo", { "index.tpui.tsx": "" });
    expect(stage).toThrow("Missing Paseo client or server entry");
    for (const [extra, field] of [
      [{ optional: "true" }, "optional"],
      [{ bundleVersion: -2 }, "bundleVersion"],
      [{ managerSummary: { id: "wrong", description: "Counts" } }, "managerSummary.id"],
      [{ managerSummary: { id: "demo", description: " " } }, "managerSummary.description"],
      [{ managerActions: [] }, "managerActions"],
      [{ managerActions: { x: { hidden: "false" } } }, "x.hidden"],
      [{ managerActions: { x: { effect: "readonly" } } }, "x.effect"],
      [{ managerActions: { x: { route: "POST /save", effect: "read" } } }, "x.effect"],
      [{ managerActions: { x: { route: "GET //other" } } }, "x.route"],
      [{ managerActions: { x: { input: [] } } }, "x.input"],
    ] as const) {
      writePlugin(src, "demo", { "index.server.ts": "" }, extra);
      expect(stage).toThrow(field);
    }
  });

  test("fails when a plugin directory is empty (uninitialized submodule)", () => {
    const root = makeRoot();
    const src = join(root, "src-plugins");
    const dest = join(root, "dest-plugins");
    mkdirSync(join(src, "paseo-alias"), { recursive: true });

    expect(() => stageBundledPlugins(src, dest)).toThrow(/git submodule update --init/);
  });

  test("stages repository bundled plugins including paseo-manager without test files and seeds enabled by default", () => {
    const root = makeRoot();
    const releaseDir = join(root, "release-repo");
    const dest = join(releaseDir, "plugins");
    const paseoHome = join(root, "paseo-home-repo");
    const repoPluginsDir = resolve(import.meta.dir, "..", "plugins");
    const staged = stageBundledPlugins(repoPluginsDir, dest);

    expect(staged).toContain("paseo-parquet");
    expect(existsSync(join(dest, ".paseo-parquet", "index.server.ts"))).toBe(true);
    expect(existsSync(join(dest, "paseo-parquet"))).toBe(false);
    expect(staged).toContain("paseo-manager");
    const manager = join(dest, "paseo-manager");
    const runtime = readdirSync(manager, { recursive: true })
      .filter((name) => statSync(join(manager, name)).isFile())
      .map((name) => name.replaceAll("\\", "/"))
      .sort();
    const manifest = resolve(import.meta.dir, "../native/tpui/manager-files.txt");
    expect(readFileSync(manifest, "utf8").trim().split(/\r?\n/)).toEqual(runtime);
    expect(staged).toContain("sortie");
    expect(staged).toContain("cua-driver");
    expect(existsSync(join(dest, "paseo-manager", "paseo-plugin.json"))).toBe(true);
    expect(existsSync(join(dest, "paseo-manager", "index.server.ts"))).toBe(true);
    expect(existsSync(join(dest, "paseo-manager", "server", "store.ts"))).toBe(true);
    expect(existsSync(join(dest, "paseo-manager", "server", "manager.test.ts"))).toBe(false);

    const synced = syncBundledPlugins({ releaseDir, paseoHome, tag: "v0.23.0-tp-manager" });
    expect(synced.seeded).toContain("paseo-manager");
    const cfg = JSON.parse(readFileSync(join(paseoHome, "config.json"), "utf8"));
    expect(cfg.pluginsEnabled).toBe(true);
    expect(cfg.plugins["paseo-manager"].enabled).toBe(true);
    expect(cfg.plugins["paseo-parquet"].enabled).toBe(false);
    expect(cfg.plugins["paseo-parquet"].path).toBe(join(paseoHome, "plugins", "paseo-parquet"));
  }, 15_000);
});

describe("tp plugins sync CLI parsing", () => {
  test("parses plugins sync with --home", () => {
    expect(parse(["plugins", "sync", "--home", "/tmp/custom-home"])).toEqual({
      command: "plugins sync",
      args: {
        home: "/tmp/custom-home",
        force: undefined,
        follow: undefined,
        lines: undefined,
        "dry-run": undefined,
        check: undefined,
        only: undefined,
        appimage: undefined,
        fix: undefined,
        apply: undefined,
        yes: undefined,
        "include-daemon": undefined,
        "install-service": undefined,
      },
      words: [],
    });
  });

  test("recovers an interrupted swap (.id.old.*) instead of misclassifying the plugin as user-removed", () => {
    const root = makeRoot();
    const releaseV1 = join(root, "release-v1");
    const releaseV2 = join(root, "release-v2");
    const paseoHome = join(root, "paseo-home");

    writePlugin(join(releaseV1, "plugins"), "sortie", { "index.server.ts": "export default 1;\n" });
    writePlugin(join(releaseV2, "plugins"), "sortie", { "index.server.ts": "export default 2;\n" });

    syncBundledPlugins({ releaseDir: releaseV1, paseoHome, tag: "v1" });

    // Simulate a crash mid-swap: target was moved to .sortie.old.12345 and stage was left behind.
    const targetDir = join(paseoHome, "plugins", "sortie");
    const backupDir = join(paseoHome, "plugins", ".sortie.old.12345");
    const stageDir = join(paseoHome, "plugins", ".sortie.stage.12345");
    require("node:fs").renameSync(targetDir, backupDir);
    mkdirSync(stageDir, { recursive: true });
    writeFileSync(join(stageDir, "partial.txt"), "half");

    const recovered = syncBundledPlugins({ releaseDir: releaseV2, paseoHome, tag: "v2" });
    expect(recovered.skippedRemoved).toEqual([]);
    expect(recovered.updated).toEqual(["sortie"]);
    expect(readFileSync(join(targetDir, "index.server.ts"), "utf8")).toBe("export default 2;\n");
    expect(existsSync(backupDir)).toBe(false);
    expect(existsSync(stageDir)).toBe(false);
  });

  test("does not mark plugin as seeded if writing config.json fails", () => {
    if (process.platform === "win32") return;
    const root = makeRoot();
    const releaseV1 = join(root, "release-v1");
    const paseoHome = join(root, "paseo-home");
    writePlugin(join(releaseV1, "plugins"), "sortie", { "index.server.ts": "export default 1;\n" });

    // Place a directory at config.json so renameSync onto config.json fails.
    mkdirSync(join(paseoHome, "config.json"), { recursive: true });
    // Read-only parse fails first with warning; instead test an existing config lock held by current PID.
    rmSync(join(paseoHome, "config.json"), { recursive: true, force: true });
    writeFileSync(join(paseoHome, ".turbopaseo-config.lock"), `${process.pid}\nheld\n`);

    expect(() => syncBundledPlugins({ releaseDir: releaseV1, paseoHome, tag: "v1" })).toThrow(/another tp/);
    // Seeded state must NOT have been written before config.json succeeded.
    expect(existsSync(join(paseoHome, "plugins", SEEDED_STATE_FILE))).toBe(false);

    rmSync(join(paseoHome, ".turbopaseo-config.lock"), { force: true });
    const retry = syncBundledPlugins({ releaseDir: releaseV1, paseoHome, tag: "v1" });
    expect(retry.skippedRemoved).toEqual([]);
    expect(existsSync(join(paseoHome, "config.json"))).toBe(true);
    expect(existsSync(join(paseoHome, "plugins", SEEDED_STATE_FILE))).toBe(true);
  });

  test("auto-enables bundled sortie only when the sortie binary is found and preserves user overrides", () => {
    const root = makeRoot();
    const releaseV1 = join(root, "release-v1");
    const releaseV2 = join(root, "release-v2");
    writePlugin(join(releaseV1, "plugins"), "sortie", { "index.server.ts": "export default 1;\n" });
    writePlugin(join(releaseV1, "plugins"), "paseo-alias", { "index.server.ts": "export default 1;\n" });
    writePlugin(join(releaseV2, "plugins"), "sortie", { "index.server.ts": "export default 2;\n" });

    // 1. Binary absent: sortie starts disabled while other bundled plugins start enabled.
    const homeAbsent = join(root, "home-absent");
    syncBundledPlugins({
      releaseDir: releaseV1,
      paseoHome: homeAbsent,
      tag: "v1",
      hasSortieBinary: () => false,
    });
    const cfgAbsent = JSON.parse(readFileSync(join(homeAbsent, "config.json"), "utf8"));
    expect(cfgAbsent.plugins["sortie"].enabled).toBe(false);
    expect(cfgAbsent.plugins["paseo-alias"].enabled).toBe(true);

    // User manually enables sortie; updating to v2 must preserve enabled: true even when binary is absent.
    cfgAbsent.plugins["sortie"].enabled = true;
    writeFileSync(join(homeAbsent, "config.json"), `${JSON.stringify(cfgAbsent, null, 2)}\n`);
    syncBundledPlugins({
      releaseDir: releaseV2,
      paseoHome: homeAbsent,
      tag: "v2",
      hasSortieBinary: () => false,
    });
    const cfgAbsentAfter = JSON.parse(readFileSync(join(homeAbsent, "config.json"), "utf8"));
    expect(cfgAbsentAfter.plugins["sortie"].enabled).toBe(true);

    // 2. Binary present: sortie starts enabled; user disabling it is preserved across updates.
    const homePresent = join(root, "home-present");
    syncBundledPlugins({
      releaseDir: releaseV1,
      paseoHome: homePresent,
      tag: "v1",
      hasSortieBinary: () => true,
    });
    const cfgPresent = JSON.parse(readFileSync(join(homePresent, "config.json"), "utf8"));
    expect(cfgPresent.plugins["sortie"].enabled).toBe(true);

    cfgPresent.plugins["sortie"].enabled = false;
    writeFileSync(join(homePresent, "config.json"), `${JSON.stringify(cfgPresent, null, 2)}\n`);
    syncBundledPlugins({
      releaseDir: releaseV2,
      paseoHome: homePresent,
      tag: "v2",
      hasSortieBinary: () => true,
    });
    const cfgPresentAfter = JSON.parse(readFileSync(join(homePresent, "config.json"), "utf8"));
    expect(cfgPresentAfter.plugins["sortie"].enabled).toBe(false);
  });

  test("detectSortieBinary checks PATH and standard ~/.local/bin locations", () => {
    const root = makeRoot();
    const emptyBin = join(root, "empty-bin");
    const pathBin = join(root, "path-bin");
    const fakeHome = join(root, "fake-home");
    const localBin = join(fakeHome, ".local", "bin");
    mkdirSync(emptyBin, { recursive: true });
    mkdirSync(pathBin, { recursive: true });
    mkdirSync(localBin, { recursive: true });

    // Negative check on Windows and POSIX (with isolated system dirs).
    expect(detectSortieBinary({ PATH: emptyBin }, fakeHome, "win32")).toBe(false);
    expect(detectSortieBinary({ PATH: emptyBin }, fakeHome, "linux", [])).toBe(false);

    // Windows executable on PATH is detected.
    writeFileSync(join(pathBin, "sortie.exe"), "MZ");
    expect(detectSortieBinary({ PATH: pathBin }, fakeHome, "win32")).toBe(true);

    if (process.platform !== "win32") {
      // Directory named sortie must not count as a binary.
      mkdirSync(join(pathBin, "sortie"), { recursive: true });
      expect(detectSortieBinary({ PATH: pathBin }, fakeHome, "linux", [])).toBe(false);
      rmSync(join(pathBin, "sortie"), { recursive: true, force: true });

      // Non-executable file in ~/.local/bin must not count on POSIX; making it executable enables detection.
      const binPath = join(localBin, "sortie");
      writeFileSync(binPath, "#!/bin/sh\n");
      chmodSync(binPath, 0o644);
      expect(detectSortieBinary({ PATH: emptyBin }, fakeHome, "linux", [])).toBe(false);

      const binOnPath = join(pathBin, "sortie");
      writeFileSync(binOnPath, "#!/bin/sh\n");
      chmodSync(binOnPath, 0o755);
      expect(detectSortieBinary({ PATH: pathBin }, fakeHome, "linux", [])).toBe(true);

      chmodSync(binPath, 0o755);
      expect(detectSortieBinary({ PATH: emptyBin }, fakeHome, "linux", [])).toBe(true);
    }
  });

  test("auto-enables bundled paseo-daybreak only when a Daybreak hardware-key session is detected and preserves user overrides", () => {
    const root = makeRoot();
    const releaseV1 = join(root, "release-v1");
    const releaseV2 = join(root, "release-v2");
    writePlugin(join(releaseV1, "plugins"), "paseo-daybreak", { "index.server.ts": "export default 1;\n" });
    writePlugin(join(releaseV1, "plugins"), "paseo-alias", { "index.server.ts": "export default 1;\n" });
    writePlugin(join(releaseV2, "plugins"), "paseo-daybreak", { "index.server.ts": "export default 2;\n" });

    // 1. No Daybreak hardware-key session: paseo-daybreak starts disabled.
    const homeAbsent = join(root, "home-daybreak-absent");
    syncBundledPlugins({
      releaseDir: releaseV1,
      paseoHome: homeAbsent,
      tag: "v1",
      hasDaybreakSession: () => false,
    });
    const cfgAbsent = JSON.parse(readFileSync(join(homeAbsent, "config.json"), "utf8"));
    expect(cfgAbsent.plugins["paseo-daybreak"].enabled).toBe(false);
    expect(cfgAbsent.plugins["paseo-alias"].enabled).toBe(true);

    // User manually enables paseo-daybreak; updating must preserve enabled: true.
    cfgAbsent.plugins["paseo-daybreak"].enabled = true;
    writeFileSync(join(homeAbsent, "config.json"), `${JSON.stringify(cfgAbsent, null, 2)}\n`);
    syncBundledPlugins({
      releaseDir: releaseV2,
      paseoHome: homeAbsent,
      tag: "v2",
      hasDaybreakSession: () => false,
    });
    const cfgAbsentAfter = JSON.parse(readFileSync(join(homeAbsent, "config.json"), "utf8"));
    expect(cfgAbsentAfter.plugins["paseo-daybreak"].enabled).toBe(true);

    // 2. Daybreak hardware-key session present: paseo-daybreak starts enabled; user disable is preserved.
    const homePresent = join(root, "home-daybreak-present");
    syncBundledPlugins({
      releaseDir: releaseV1,
      paseoHome: homePresent,
      tag: "v1",
      hasDaybreakSession: () => true,
    });
    const cfgPresent = JSON.parse(readFileSync(join(homePresent, "config.json"), "utf8"));
    expect(cfgPresent.plugins["paseo-daybreak"].enabled).toBe(true);

    cfgPresent.plugins["paseo-daybreak"].enabled = false;
    writeFileSync(join(homePresent, "config.json"), `${JSON.stringify(cfgPresent, null, 2)}\n`);
    syncBundledPlugins({
      releaseDir: releaseV2,
      paseoHome: homePresent,
      tag: "v2",
      hasDaybreakSession: () => true,
    });
    const cfgPresentAfter = JSON.parse(readFileSync(join(homePresent, "config.json"), "utf8"));
    expect(cfgPresentAfter.plugins["paseo-daybreak"].enabled).toBe(false);
  });

  test("detectDaybreakSession requires an active hardware-key ChatGPT login and Daybreak model access", () => {
    const root = makeRoot();
    const nowSec = 1_800_000_000;
    const makeJwt = (header: Record<string, unknown>, payload: Record<string, unknown>): string => {
      const enc = (obj: Record<string, unknown>) =>
        Buffer.from(JSON.stringify(obj), "utf8").toString("base64url");
      return `${enc(header)}.${enc(payload)}.sig`;
    };
    const writeCodex = (
      dir: string,
      opts: {
        authMode?: string;
        alg?: string;
        iss?: string;
        exp?: number;
        amr?: string[];
        accountId?: string;
        cyber?: string[];
        availability?: string;
      } = {},
    ) => {
      mkdirSync(dir, { recursive: true });
      const accountId = opts.accountId ?? "acct_123";
      const token = makeJwt(
        { alg: opts.alg ?? "RS256", typ: "JWT" },
        {
          iss: opts.iss ?? "https://auth.openai.com",
          exp: opts.exp ?? nowSec + 3600,
          session_id: "sess_abc",
          "https://api.openai.com/auth": {
            chatgpt_account_id: accountId,
            amr: opts.amr ?? ["hwk", "pwd"],
          },
        },
      );
      writeFileSync(
        join(dir, "auth.json"),
        JSON.stringify({
          auth_mode: opts.authMode ?? "chatgpt",
          tokens: { account_id: accountId, access_token: token },
        }),
      );
      writeFileSync(
        join(dir, "models_cache.json"),
        JSON.stringify({
          models: [
            {
              slug: "gpt-5.3-codex",
              available_access_programs: {
                daybreak_availability: opts.availability ?? "available",
                cyber: opts.cyber ?? ["daybreak_blue"],
              },
            },
          ],
        }),
      );
    };

    const emptyHome = join(root, "empty-home");
    mkdirSync(emptyHome, { recursive: true });
    expect(detectDaybreakSession({}, emptyHome, undefined, nowSec)).toBe(false);

    // Non-HW-key login must not match.
    const noHwkHome = join(root, "no-hwk");
    writeCodex(join(noHwkHome, ".codex"), { amr: ["pwd", "mfa"] });
    expect(detectDaybreakSession({}, noHwkHome, undefined, nowSec)).toBe(false);

    // Expired token must not match.
    const expiredHome = join(root, "expired");
    writeCodex(join(expiredHome, ".codex"), { exp: nowSec - 60 });
    expect(detectDaybreakSession({}, expiredHome, undefined, nowSec)).toBe(false);

    // Non-Daybreak models must not match.
    const noProgramHome = join(root, "no-program");
    writeCodex(join(noProgramHome, ".codex"), { cyber: ["other_program"] });
    expect(detectDaybreakSession({}, noProgramHome, undefined, nowSec)).toBe(false);

    // Valid HW-key + daybreak_blue login matches; API key env vars disable default Codex home.
    const okHome = join(root, "ok-home");
    writeCodex(join(okHome, ".codex"), { cyber: ["daybreak_blue"] });
    expect(detectDaybreakSession({}, okHome, undefined, nowSec)).toBe(true);
    expect(detectDaybreakSession({ OPENAI_API_KEY: "sk-test" }, okHome, undefined, nowSec)).toBe(false);
    expect(detectDaybreakSession({ CODEX_API_KEY: "sk-test" }, okHome, undefined, nowSec)).toBe(false);

    // Eligible managed account under <paseoHome>/paseo-subscriptions/data/homes/ also matches.
    const paseoHome = join(root, "paseo-home");
    writeCodex(join(paseoHome, "paseo-subscriptions", "data", "homes", "codex-work"), {
      cyber: ["daybreak_red"],
    });
    expect(detectDaybreakSession({}, emptyHome, paseoHome, nowSec)).toBe(true);
  });
});

describe("isUnmigratedExistingPaseoHome", () => {
  test("returns false for missing, empty, or plugin-only homes", () => {
    const root = makeRoot();
    expect(isUnmigratedExistingPaseoHome(join(root, "does-not-exist"))).toBe(false);

    const emptyHome = join(root, "empty-home");
    mkdirSync(emptyHome, { recursive: true });
    expect(isUnmigratedExistingPaseoHome(emptyHome)).toBe(false);

    const userPluginOnly = join(root, "plugin-only");
    mkdirSync(join(userPluginOnly, "plugins", "custom"), { recursive: true });
    writeFileSync(join(userPluginOnly, "plugins", "custom", "index.server.ts"), "export default {};\n");
    expect(isUnmigratedExistingPaseoHome(userPluginOnly)).toBe(false);
  });

  test("returns true when regular Paseo files exist without TurboPaseo plugin state", () => {
    const root = makeRoot();
    for (const marker of [
      "config.json",
      "paseo.db",
      "daemon.sqlite",
      "daemon.pid",
      "paseo.pid",
      "daemon.sock",
      "paseo.sock",
    ]) {
      const home = join(root, `existing-${marker.replace(/\./g, "-")}`);
      mkdirSync(home, { recursive: true });
      writeFileSync(join(home, marker), "existing-data");
      expect(isUnmigratedExistingPaseoHome(home)).toBe(true);
      expect(hasTurboPaseoPluginState(home)).toBe(false);
    }
  });

  test("returns false once TurboPaseo plugin state or bundled markers exist", () => {
    const root = makeRoot();

    const withSeededState = join(root, "seeded-state");
    mkdirSync(join(withSeededState, "plugins"), { recursive: true });
    writeFileSync(join(withSeededState, "config.json"), '{"version":1}\n');
    writeFileSync(join(withSeededState, "plugins", SEEDED_STATE_FILE), '{"version":1,"seeded":["sortie"]}\n');
    expect(hasTurboPaseoPluginState(withSeededState)).toBe(true);
    expect(isUnmigratedExistingPaseoHome(withSeededState)).toBe(false);

    const withLegacyState = join(root, "legacy-state");
    mkdirSync(withLegacyState, { recursive: true });
    writeFileSync(join(withLegacyState, "config.json"), '{"version":1}\n');
    writeFileSync(join(withLegacyState, LEGACY_BUNDLED_STATE_FILE), '{"version":1}\n');
    expect(hasTurboPaseoPluginState(withLegacyState)).toBe(true);
    expect(isUnmigratedExistingPaseoHome(withLegacyState)).toBe(false);

    const withPluginMarker = join(root, "plugin-marker");
    mkdirSync(join(withPluginMarker, "plugins", "sortie"), { recursive: true });
    writeFileSync(join(withPluginMarker, "paseo.db"), "sqlite-bytes");
    writeFileSync(join(withPluginMarker, "plugins", "sortie", BUNDLED_MARKER), '{"version":1,"id":"sortie"}\n');
    expect(hasTurboPaseoPluginState(withPluginMarker)).toBe(true);
    expect(isUnmigratedExistingPaseoHome(withPluginMarker)).toBe(false);
  });

  test("hasBundledPlugins reflects whether a release contains valid bundled plugins", () => {
    const root = makeRoot();
    const emptyRelease = join(root, "release-empty");
    mkdirSync(emptyRelease, { recursive: true });
    expect(hasBundledPlugins(emptyRelease)).toBe(false);

    const withPlugins = join(root, "release-bundled");
    writePlugin(join(withPlugins, "plugins"), "sortie", { "index.server.ts": "export default 1;\n" });
    expect(hasBundledPlugins(withPlugins)).toBe(true);
  });
});

describe("tp install safe side-by-side preservation", () => {
  const TP_ENTRY = resolve(import.meta.dir, "index.ts");

  function writeMockRelease(dir: string, name: string, pluginVer: string, includeUi: boolean): string {
    mkdirSync(dir, { recursive: true });
    const file = join(dir, name);
    const body = [
      "#!/bin/sh",
      'case "$1" in --unpack=*) ;; *) exit 1 ;; esac',
      'mkdir "${1#--unpack=}" && cd "${1#--unpack=}" || exit 1',
      `printf '#!/bin/sh\\necho paseo-tp-${pluginVer}\\n' > paseo-tp`,
      "chmod 755 paseo-tp",
      'printf \'{"version":"0.23.0"}\' > package.json',
      "mkdir -p plugins/sortie plugins/paseo-alias",
      'printf \'{"id":"sortie"}\' > plugins/sortie/paseo-plugin.json',
      `printf 'sortie-${pluginVer}\\n' > plugins/sortie/index.server.ts`,
      'printf \'{"id":"paseo-alias"}\' > plugins/paseo-alias/paseo-plugin.json',
      `printf 'alias-${pluginVer}\\n' > plugins/paseo-alias/index.server.ts`,
      "",
    ].join("\n");
    writeFileSync(file, body);
    chmodSync(file, 0o755);
    const digest = createHash("sha256").update(readFileSync(file)).digest("hex");
    writeFileSync(`${file}.sha256`, `${digest}  ${name}\n`);

    if (includeUi && process.platform === "linux" && process.arch === "x64") {
      const uiName = "tpui-linux-x64";
      const uiFile = join(dir, uiName);
      const uiBody = [
        "#!/bin/sh",
        'case "$1" in',
        '  --version) echo "tpui 0.23.0"; exit 0 ;;',
        "  desktop-files)",
        '    printf \'[Desktop Entry]\\nName=TurboPaseo\\nExec=tpui\\nIcon=tpui\\n\' > "$2/turbopaseo.desktop"',
        '    : > "$2/tpui.png"',
        "    exit 0 ;;",
        "  *) exit 1 ;;",
        "esac",
        "",
      ].join("\n");
      writeFileSync(uiFile, uiBody);
      chmodSync(uiFile, 0o755);
      const uiDigest = createHash("sha256").update(readFileSync(uiFile)).digest("hex");
      writeFileSync(`${uiFile}.sha256`, `${uiDigest}  ${uiName}\n`);
    }
    return file;
  }

  function runTp(home: string, prefix: string, paseoHome: string, args: string[]) {
    return spawnSync(process.execPath, [TP_ENTRY, ...args], {
      env: {
        ...process.env,
        HOME: home,
        XDG_CONFIG_HOME: join(home, ".config"),
        TP_PREFIX: prefix,
        PASEO_HOME: paseoHome,
      },
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
    });
  }

  test("preserves existing regular Paseo install byte-for-byte until tp plugins sync or tp migrate", () => {
    if (process.platform === "win32") return;
    const root = makeRoot();
    const home = join(root, "home");
    const prefix = join(home, ".local");
    const binDir = join(prefix, "bin");
    const paseoHome = join(home, ".paseo");
    const systemdDir = join(home, ".config", "systemd", "user");
    const appsDir = join(prefix, "share", "applications");

    mkdirSync(binDir, { recursive: true });
    mkdirSync(paseoHome, { recursive: true });
    mkdirSync(systemdDir, { recursive: true });
    mkdirSync(appsDir, { recursive: true });

    const existingPaseoBin = join(binDir, "paseo");
    const existingConfig = join(paseoHome, "config.json");
    const existingDb = join(paseoHome, "paseo.db");
    const existingService = join(systemdDir, "paseo.service");
    const existingDesktop = join(appsDir, "paseo.desktop");

    const origBinBytes = Buffer.from("#!/bin/sh\necho regular-paseo\n");
    const origConfigBytes = Buffer.from('{\n  "version": 1,\n  "daemon": { "listen": "127.0.0.1:6767" }\n}\n');
    const origDbBytes = Buffer.from("SQLite format 3\0regular-paseo-db-bytes");
    const origServiceBytes = Buffer.from("[Unit]\nDescription=Regular Paseo\n[Service]\nExecStart=/usr/bin/paseo daemon run\n");
    const origDesktopBytes = Buffer.from("[Desktop Entry]\nName=Paseo\nExec=paseo\n");

    writeFileSync(existingPaseoBin, origBinBytes);
    chmodSync(existingPaseoBin, 0o755);
    writeFileSync(existingConfig, origConfigBytes);
    writeFileSync(existingDb, origDbBytes);
    writeFileSync(existingService, origServiceBytes);
    writeFileSync(existingDesktop, origDesktopBytes);

    const rel1 = writeMockRelease(join(root, "dist-v1"), "paseo-tp-v1", "v1", true);
    const res1 = runTp(home, prefix, paseoHome, ["-o", "text", "install", rel1]);
    expect(res1.status).toBe(0);

    // Existing regular Paseo files stay byte-for-byte untouched.
    expect(Buffer.compare(readFileSync(existingPaseoBin), origBinBytes)).toBe(0);
    expect(lstatSync(existingPaseoBin).isSymbolicLink()).toBe(false);
    expect(Buffer.compare(readFileSync(existingConfig), origConfigBytes)).toBe(0);
    expect(Buffer.compare(readFileSync(existingDb), origDbBytes)).toBe(0);
    expect(Buffer.compare(readFileSync(existingService), origServiceBytes)).toBe(0);
    expect(Buffer.compare(readFileSync(existingDesktop), origDesktopBytes)).toBe(0);
    expect(existsSync(join(paseoHome, "plugins"))).toBe(false);

    // Migration guidance printed to stderr.
    expect(res1.stderr).toContain("existing Paseo installation detected");
    expect(res1.stderr).toContain("tp migrate");
    expect(res1.stderr).toContain("tp plugins sync");

    // TurboPaseo binaries installed cleanly side-by-side.
    expect(existsSync(join(binDir, "paseo-tp"))).toBe(true);
    expect(lstatSync(join(binDir, "paseo-tp")).isSymbolicLink()).toBe(true);
    if (process.platform === "linux" && process.arch === "x64") {
      expect(existsSync(join(binDir, "tpui"))).toBe(true);
      expect(lstatSync(join(binDir, "tpui")).isSymbolicLink()).toBe(true);
      expect(existsSync(join(appsDir, "turbopaseo.desktop"))).toBe(true);
    }

    // Explicit `tp plugins sync` seeds bundled plugins and preserves existing config fields.
    const syncRes = runTp(home, prefix, paseoHome, ["plugins", "sync", "--home", paseoHome]);
    expect(syncRes.status).toBe(0);
    const syncData = JSON.parse(syncRes.stdout);
    expect(syncData.seeded).toEqual(["paseo-alias", "sortie"]);
    expect(readFileSync(join(paseoHome, "plugins", "sortie", "index.server.ts"), "utf8")).toBe("sortie-v1\n");
    const seededCfg = JSON.parse(readFileSync(existingConfig, "utf8"));
    expect(seededCfg.daemon.listen).toBe("127.0.0.1:6767");
    expect(seededCfg.plugins["sortie"]).toBeDefined();

    // Once seeded by TurboPaseo, subsequent `tp install` updates bundled plugins normally.
    const rel2 = writeMockRelease(join(root, "dist-v2"), "paseo-tp-v2", "v2", false);
    const res2 = runTp(home, prefix, paseoHome, ["-o", "text", "install", rel2]);
    expect(res2.status).toBe(0);
    expect(readFileSync(join(paseoHome, "plugins", "sortie", "index.server.ts"), "utf8")).toBe("sortie-v2\n");
    expect(Buffer.compare(readFileSync(existingPaseoBin), origBinBytes)).toBe(0);
  });

  test("does not create ~/.local/bin/paseo alias on unmigrated home when bin/paseo is absent", () => {
    if (process.platform === "win32") return;
    const root = makeRoot();
    const home = join(root, "home");
    const prefix = join(home, ".local");
    const binDir = join(prefix, "bin");
    const paseoHome = join(home, ".paseo");
    mkdirSync(paseoHome, { recursive: true });
    const origConfig = Buffer.from('{"version":1}\n');
    writeFileSync(join(paseoHome, "config.json"), origConfig);

    const rel1 = writeMockRelease(join(root, "dist-v1"), "paseo-tp-v1", "v1", false);
    const res = runTp(home, prefix, paseoHome, ["-o", "text", "install", rel1]);
    expect(res.status).toBe(0);
    expect(existsSync(join(binDir, "paseo-tp"))).toBe(true);
    expect(existsSync(join(binDir, "paseo"))).toBe(false);
    expect(Buffer.compare(readFileSync(join(paseoHome, "config.json")), origConfig)).toBe(0);
    expect(existsSync(join(paseoHome, "plugins"))).toBe(false);
  });

  test("seeds bundled plugins normally on a fresh home", () => {
    if (process.platform === "win32") return;
    const root = makeRoot();
    const home = join(root, "home");
    const prefix = join(home, ".local");
    const binDir = join(prefix, "bin");
    const paseoHome = join(home, ".paseo");
    mkdirSync(home, { recursive: true });

    const rel1 = writeMockRelease(join(root, "dist-v1"), "paseo-tp-v1", "v1", false);
    const res = runTp(home, prefix, paseoHome, ["-o", "text", "install", rel1]);
    expect(res.status).toBe(0);
    expect(readFileSync(join(paseoHome, "plugins", "sortie", "index.server.ts"), "utf8")).toBe("sortie-v1\n");
    expect(existsSync(join(paseoHome, "plugins", SEEDED_STATE_FILE))).toBe(true);
    expect(existsSync(join(paseoHome, "config.json"))).toBe(true);
    expect(readlinkSync(join(binDir, "paseo"))).toBe(join(prefix, "opt", "turbopaseo", "current", "paseo-tp"));
  });
});
