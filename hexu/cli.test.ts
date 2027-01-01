import { afterAll, beforeAll, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkSetting, parse, schema } from "./cli.ts";
import { DAEMON_SETTINGS, MOUNTS, normalizeDaemonSetting, SETTINGS } from "./settings.ts";
import { sha256Bytes, uiAssetSpec } from "./updates.ts";

const root = mkdtempSync(join(tmpdir(), "hexu-cli-"));
const cli = join(root, "index.js");
const env = {
  ...process.env,
  HOME: root,
  HEXU_PREFIX: join(root, "prefix"),
  PASEO_HOME: join(root, "daemon"),
  XDG_CONFIG_HOME: join(root, "config"),
};

beforeAll(async () => {
  // Use a fixed launcher version without depending on a generated hexu/version.ts.
  const build = await Bun.build({
    entrypoints: [join(import.meta.dir, "index.ts")],
    target: "bun",
    plugins: [{
      name: "test-version",
      setup(builder) {
        builder.onResolve({ filter: /^\.\/version\.ts$/ }, () => ({ path: "version", namespace: "fixture" }));
        builder.onLoad({ filter: /.*/, namespace: "fixture" }, () => ({ contents: 'export const VERSION = "1.0.0";', loader: "js" }));
      },
    }],
  });
  if (!build.success) throw new AggregateError(build.logs);
  await Bun.write(cli, build.outputs[0]);
});

afterAll(() => rmSync(root, { recursive: true, force: true }));

function config(...args: string[]) {
  const run = Bun.spawnSync([process.execPath, cli, "config", ...args, "--json"], { env });
  return JSON.parse((run.exitCode ? run.stderr : run.stdout).toString());
}

test("all launcher and daemon keys have matching defaults, schema and list output", () => {
  const doc = schema(["config", "list"]) as { commands: { output_fields: any[] }[] };
  const [items, path] = doc.commands[0].output_fields;
  expect([items.name, path.name]).toEqual(["items", "path"]);
  const list = config("list");
  const names = [...Object.keys(SETTINGS), ...Object.keys(DAEMON_SETTINGS)];
  expect(items.items.fields[0].enum).toEqual(names);
  expect(list.items.map((row: { name: string }) => row.name)).toEqual(names);
  for (const row of list.items) {
    expect(row.value).toBe(row.default);
    expect(row.description.length).toBeGreaterThan(0);
  }
  for (const name of ["__proto__", "constructor", "toString"]) expect(() => checkSetting(name)).toThrow(/unknown setting/);
  expect(() => parse(["status", "--home", " "])).toThrow(/needs a value/);
  expect(() => parse(["status", "--home", "--json"])).toThrow(/needs a value/);
  expect(() => parse(["events", "--host", "--json"])).toThrow(/needs a value/);
});

test("config writes normalized private launcher settings and reports malformed keys", () => {
  const { path } = config();
  expect(config("set", "memory", " 256m ")).toMatchObject({ value: "256M", changed: true });
  if (process.platform !== "win32") expect(statSync(path).mode & 0o777).toBe(0o600);
  expect(config("unset", "memory")).toMatchObject({ value: "80%", changed: true });
  writeFileSync(path, '{"constructor":"none"}');
  try {
    expect(config().error.kind).toBe("parse");
  } finally {
    rmSync(path);
  }
});

test("resource limits reject overflow, invalid percentages and below-minimum values", () => {
  for (const name of ["cpu", "memory", "swap", "tasks"] as const) {
    const invalid = ["0%", "101%", "9".repeat(400) + (name === "memory" || name === "swap" ? "G" : "")];
    for (const bad of invalid) {
      expect(SETTINGS[name].check(bad)).toBe(false);
      expect(() => normalizeDaemonSetting(`workspace-${name}`, bad)).toThrow();
    }
  }
  expect(SETTINGS.memory.check("255M")).toBe(false);
  expect(SETTINGS.tasks.check("99")).toBe(false);
  expect(SETTINGS.cpu.check("0.1")).toBe(true);
  expect(SETTINGS.swap.check("0")).toBe(true);
  expect(normalizeDaemonSetting("workspace-memory", "16m")).toBe("16M");
  expect(normalizeDaemonSetting("workspace-tasks", "016")).toBe("16");
  expect(() => normalizeDaemonSetting("workspace-tasks", "4294967296")).toThrow();
  expect(() => normalizeDaemonSetting("workspace-sandbox", "invalid")).toThrow();
  expect(() => normalizeDaemonSetting("ugit", "on")).toThrow();
  expect(() => normalizeDaemonSetting("worktrees-root", "  ")).toThrow();
  for (const key of Object.keys(MOUNTS)) {
    for (const value of ["none", "tmpfs", "/mnt/test path"]) expect(SETTINGS[key].check(value)).toBe(true);
    for (const value of ["relative", "/bad\0path"]) expect(SETTINGS[key].check(value)).toBe(false);
  }
});

test("daemon settings read the selected home independently of launcher settings", () => {
  const home = join(root, "other");
  mkdirSync(home);
  writeFileSync(join(home, "config.json"), JSON.stringify({
    daemon: { git: { useUgit: false }, workspaceSandbox: { mode: "auto", tasks: 64 } },
    worktrees: { root: "my trees" },
  }));
  const get = (name: string) => config("get", name, "--home", home).value;
  expect(get("ugit")).toBe("false");
  expect(get("worktrees-root")).toBe("my trees");
  expect(get("workspace-sandbox")).toBe("auto");
  expect(get("workspace-tasks")).toBe("64");
  expect(config("get", "ugit").value).toBe("auto");
});

async function check(fetch: (request: Request) => Response | Promise<Response>, ...args: string[]) {
  const server = Bun.serve({ hostname: "127.0.0.1", port: 0, fetch });
  try {
    const child = Bun.spawn([process.execPath, cli, "update", "--check", "--json", ...args], {
      env: { ...env, HEXU_GITHUB: server.url.origin },
      stdout: "pipe",
      stderr: "pipe",
    });
    const [code, stdout, stderr] = await Promise.all([child.exited, child.stdout.text(), child.stderr.text()]);
    return { code, stdout, stderr };
  } finally {
    server.stop(true);
  }
}

test("release metadata and checksums each run concurrently", async () => {
  const platform = process.platform === "win32" ? "windows" : process.platform;
  const host = `${platform}-${process.arch}`;
  const ui = uiAssetSpec(host, false);
  const hexu = `hexu-${host}${platform === "windows" ? ".exe" : ""}`;
  const metadata = Promise.withResolvers<void>();
  const checksums = Promise.withResolvers<void>();
  const requests: string[] = [];
  const result = await check(async (req) => {
    const path = new URL(req.url).pathname;
    expect(req.headers.get("connection")).toBe("close");
    requests.push(path);
    if (path.endsWith("/latest")) {
      metadata.resolve();
      return new Response(null, { status: 302, headers: { location: "/releases/tag/v2" } });
    }
    if (path.endsWith("/releases")) {
      await metadata.promise;
      return Response.json([{}, { tag_name: "hexu-v2.0.0", assets: [{ name: hexu }] }]);
    }
    if (ui && path.endsWith(hexu + ".sha256")) await checksums.promise;
    if (ui && path.endsWith(ui.asset + ".sha256")) checksums.resolve();
    return new Response("a".repeat(64));
  });
  expect(result.code).toBe(0);
  expect(JSON.parse(result.stdout)).toMatchObject({ hexu_update_available: true, tag: "v2" });
  expect(requests.length).toBe(ui ? 4 : 3);
}, 10000);

test("a stalled checksum body returns a timeout instead of reporting up to date", async () => {
  const result = await check((req) => {
    if (new URL(req.url).pathname.endsWith("/releases")) {
      const os = process.platform === "win32" ? "windows" : process.platform;
      const name = `hexu-${os}-${process.arch}${os === "windows" ? ".exe" : ""}`;
      return Response.json([{ tag_name: "hexu-v2.0.0", assets: [{ name }] }]);
    }
    return new Response(new ReadableStream({ start(controller) { controller.enqueue(new Uint8Array([97])); } }));
  }, "--only-hexu");
  expect(result.code).toBe(6);
  expect(JSON.parse(result.stderr).error.kind).toBe("timeout");
}, 10000);

test.skipIf(process.platform === "win32")("doctor reports only drifted installed skills through issues and never edits them", () => {
  const home = mkdtempSync(join(root, "skills-"));
  const opt = join(home, "opt", "hexu");
  const release = join(opt, "fixture");
  const daemon = join(home, "daemon");
  const write = (dir: string, name: string, text: string) => {
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, name), text);
  };
  write(daemon, "config.json", JSON.stringify({ daemon: { listen: "127.0.0.1:47891" } }));
  write(release, "hexud", "");
  symlinkSync("fixture", join(opt, "current"));
  const issues = () => {
    const run = Bun.spawnSync([process.execPath, cli, "doctor", "--json"], {
      env: { ...env, HOME: home, HEXU_PREFIX: home, PASEO_HOME: daemon, CODEX_HOME: join(home, ".codex") },
    });
    expect(run.exitCode, run.stderr.toString()).toBe(0);
    return JSON.parse(run.stdout.toString()).issues.filter((issue: string) => issue.startsWith("Outdated local skill: "));
  };
  const current = "current";
  const hash = sha256Bytes(Buffer.from(current));
  write(release, "hexu-ui-skills.sha256", `${hash}  hexu-ui-plugin/SKILL.md\n${hash}  hexu-ui-plugin/scripts/preview.ts\n`);
  for (const name of ["paseo", "hexu", "paseo-help"]) write(join(release, "skills", name), "SKILL.md", current);
  const paseo = join(home, ".agents/skills/paseo");
  const turbo = join(home, ".gemini/config/skills/hexu");
  const plugin = join(home, ".cursor/skills/hexu-ui-plugin");
  for (const dir of [paseo, turbo, plugin]) write(dir, "SKILL.md", current);
  write(join(plugin, "scripts"), "preview.ts", current);
  expect(issues()).toEqual([]);
  symlinkSync(join(home, ".agents"), join(home, ".claude"));
  for (const dir of [paseo, turbo]) write(dir, "SKILL.md", "old");
  write(join(plugin, "scripts"), "preview.ts", "old");
  const found = issues();
  expect(found).toHaveLength(3);
  for (const dir of [paseo, turbo, plugin]) expect(found.join("\n")).toContain(dir);
  expect(readFileSync(join(paseo, "SKILL.md"), "utf8")).toBe("old");
  write(release, ".hexu-tag", "release-a");
  write(release, ".hexu-ui-tag", "release-b");
  expect(issues().join("\n")).not.toContain(plugin);
});
