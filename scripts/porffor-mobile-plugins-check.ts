// Exercise the public Paseo plugin path independently of TPUI's SDK adapters.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { stageBundledPlugins } from "./stage-bundled-plugins.ts";
import { syncBundledPlugins } from "../tp/plugins.ts";

const root = resolve(".."); // Make runs this from the Paseo checkout.
const version = (name: string) => JSON.parse(readFileSync(join(root, "paseo/packages", name, "package.json"), "utf8")).version;
const appVersion = version("app");
const daemonVersion = version("server");
const alias = "paseo-alias";
const manager = "paseo-manager";

async function checkMobile(port: number, platform: "ios" | "android", bundle: string) {
  const { DaemonClient } = await import("../paseo/packages/server/src/server/test-utils/daemon-client.ts");
  const { assertPluginCompatibility } = await import("../paseo/packages/protocol/dist/plugin-requirements.js");
  const client = new DaemonClient({
    url: `ws://127.0.0.1:${port}/ws`,
    clientType: "mobile",
    clientInfo: { name: "Plugin check", platform, appKind: "mobile" },
    appVersion,
    reconnect: { enabled: false },
  });
  try {
    await client.connect();
    const catalog = await client.getPluginCatalog();
    const entry = catalog.find(({ id }) => id === alias);
    assert.ok(entry, "Missing Alias client");
    assert.equal(entry.clientBundle, bundle);
    assert.equal(entry.clientBundleHash, createHash("sha256").update(bundle).digest("hex"));
    assertPluginCompatibility({ ...entry, version: appVersion, runtime: "app" });
    assert.ok(!catalog.some(({ id }) => id === "paseo-parquet"));
    assert.deepEqual(await client.getPluginCatalog(), catalog);
    assert.ok(catalog.some(({ id }) => id === manager), "Missing Manager client");
    if (platform === "ios") {
      await client.invokePluginRpc(manager, "manager.set_name", { name: "Mobile fixture" });
      await client.invokePluginRpc(manager, "manager.memory.remember", { key: "sample", value: "mobile" });
    }
    const status = await client.invokePluginRpc(manager, "manager.status", {}) as { name: string; memoryCount: number };
    assert.equal(status.name, "Mobile fixture");
    assert.equal(status.memoryCount, 1);
    const settings = await client.invokePluginRpc(alias, "settings.aliases.read", {}) as { revision: string };
    const signal = AbortSignal.timeout(10_000);
    const watch = client.observePluginRpc(alias, "alias.watch", {}, { signal });
    try {
      const first = new Promise<unknown>((resolve, reject) => {
        signal.addEventListener("abort", () => reject(signal.reason), { once: true });
        watch.subscribe({
          snapshot() {},
          update(message) {
            if (message.type === "plugin.rpc.event") resolve(message.payload.event);
            if (message.type === "plugin.rpc.closed") reject(new Error("Alias watch closed"));
          },
          error: reject,
        });
      });
      const [, event] = await Promise.all([watch.ready, first]);
      assert.deepEqual(event, { aliases: {}, revision: settings.revision });
    } finally {
      await watch.release();
    }
    console.log(`ok: ${platform} catalog, cache, shared Manager state, settings RPC and subscription`);
  } finally {
    await client.close();
  }
}

async function main(dir: string) {
  process.env.HEXU_HOME = join(dir, ".hexu");
  process.env.PASEO_MANAGER_MEMORY_BACKEND = "json";
  process.env.PASEO_HOME = join(dir, "daemon");
  const { compileDirectoryPlugin } = await import("../paseo/packages/server/src/server/plugins/compiler-build.ts");
  const { createTestPaseoDaemon } = await import("../paseo/packages/server/src/server/test-utils/paseo-daemon.ts");
  const { assertPluginCompatibility } = await import("../paseo/packages/protocol/dist/plugin-requirements.js");
  const releaseDir = join(dir, "release");
  const paseoHome = join(dir, "home");
  const ids = stageBundledPlugins(join(root, "plugins"), join(releaseDir, "plugins"));
  const { seeded } = syncBundledPlugins({
    releaseDir, paseoHome, tag: "test", hasDaybreakSession: () => false, hasSortieBinary: () => false,
  });
  assert.deepEqual(seeded.sort(), ids.sort());
  const { plugins } = JSON.parse(readFileSync(join(paseoHome, "config.json"), "utf8"));
  assert.equal(plugins["paseo-parquet"].enabled, false);
  const hermes = resolve("node_modules/hermes-compiler/hermesc/linux64-bin/hermesc");
  let aliasBundle: string | undefined;
  for (const id of ids) {
    const { manifest, clientBundle } = await compileDirectoryPlugin(plugins[id].path, daemonVersion);
    assert.equal(manifest.id, id);
    if (clientBundle === null) {
      assert.ok(["paseo-visual-ask", "paseo-parquet"].includes(id), `Lost the Paseo client for ${id}`);
      console.log(`ok: ${id} server only`);
      continue;
    }
    assertPluginCompatibility({ ...manifest, version: appVersion, runtime: "app" });
    const source = join(dir, id + ".js");
    writeFileSync(source, clientBundle);
    execFileSync(hermes, ["-emit-binary", "-out", source + ".hbc", source]);
    if (id === alias) aliasBundle = clientBundle;
    console.log(`ok: ${id} compiled for Hermes`);
  }
  assert.ok(aliasBundle);
  const daemon = await createTestPaseoDaemon({
    daemonVersion, pluginsEnabled: true,
    plugins: { [alias]: plugins[alias], [manager]: plugins[manager], "paseo-parquet": plugins["paseo-parquet"] },
  });
  try {
    await checkMobile(daemon.port, "ios", aliasBundle);
    await checkMobile(daemon.port, "android", aliasBundle);
    if (process.env.CHECK_HEXU === "1") {
      const { promisify } = await import("node:util");
      const { execFile } = await import("node:child_process");
      for (const command of ["agent list", "workspace list", "plugin list", "manager status"]) {
        const { stdout } = await promisify(execFile)(join(root, "bin/hexu"),
          ["--json", ...command.split(" "), "--host", "ws://127.0.0.1:" + daemon.port], { timeout: 20000 });
        const result = JSON.parse(stdout);
        if (command === "manager status") assert.equal(result.name, "Mobile fixture");
        else assert.ok(Array.isArray(result.items));
        if (command === "plugin list") {
          const entries = new Map<string, { enabled: boolean }>(result.items.map((item: { id: string }) => [item.id, item]));
          assert.equal(entries.get(manager)?.enabled, true);
          assert.equal(entries.get("paseo-parquet")?.enabled, false);
        }
        console.log("ok: hexu " + command);
      }
    }
    const id = readFileSync(join(daemon.paseoHome, "server-id"), "utf8").trim();
    const scope = createHash("sha256").update(id).digest("hex");
    const store = join(dir, ".hexu", "manager", "paseo", scope);
    for (const file of ["state.json", "memory.json"]) {
      assert.ok(existsSync(join(store, file)), "Manager data missing from " + store);
      assert.ok(!existsSync(join(daemon.paseoHome, "plugin-data", manager, file)));
    }
  } finally {
    await daemon.close();
  }
}

const dir = mkdtempSync(join(tmpdir(), "tp-mobile-check-"));
main(dir).finally(() => rmSync(dir, { recursive: true, force: true })).catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
