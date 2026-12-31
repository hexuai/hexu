// Drives a tpui with the `bench` feature through a session: 320 agents of tpui-session-daemon.ts, a long
// conversation and a diff. Prints what the frames of each part cost. It has a home, an X server and no
// sound of its own. Needs Xvfb and a Vulkan driver, which can be Mesa's for the CPU.
// usage: tpui-session.ts <tpui> [TPUI_SCRIPT]
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const [bin, script = "warm=16,idle=5,hover=8,scroll=8,sidebar=8,click_composer=1,type=8"] = Bun.argv.slice(2);
if (!bin) {
  console.error("usage: tpui-session.ts <tpui> [script]");
  process.exit(2);
}
const work = mkdtempSync(join(tmpdir(), "tpui-session-"));
const dir = (name: string) => {
  mkdirSync(join(work, name), { recursive: true, mode: 0o700 });
  return join(work, name);
};
const [width, height] = [2419, 1623];
const running: Bun.Subprocess[] = [];
try {
  // The first project has changes for the explorer to show.
  const code = dir("code");
  for (let i = 0; i < 20; i++) dir(`code/project-${i}/src`);
  const project = join(code, "project-0");
  const parts = (line: (i: number) => string) => {
    for (let f = 0; f < 12; f++) {
      const text = Array.from(
        { length: 300 },
        (_, i) => `fn line_${i}() -> usize { ${line(i)} } // part ${f}\n`,
      );
      writeFileSync(join(project, `src/part_${f}.rs`), text.join(""));
    }
  };
  const who = ["-c", "user.name=x", "-c", "user.email=x@x"];
  const git = (...args: string[]) => {
    const { success, stderr } = Bun.spawnSync(["git", ...who, ...args], {
      cwd: project,
      env: { ...process.env, GIT_CONFIG_GLOBAL: "/dev/null" },
    });
    if (!success) throw new Error(`git ${args[0]}: ${stderr}`);
  };
  parts((i) => `${i} * 2`);
  git("init", "-q");
  git("add", ".");
  git("commit", "-qm", "a");
  parts((i) => `${i} * ${i % 9 ? 2 : 3}`);

  const daemon = Bun.spawn([process.execPath, join(import.meta.dir, "tpui-session-daemon.ts")], {
    env: { ...process.env, ROOT: code, PORT: "0", PACE: "100" },
    stdout: "pipe",
  });
  running.push(daemon);
  const { value } = await daemon.stdout.getReader().read();
  const url = `ws://127.0.0.1:${new TextDecoder().decode(value).trim()}/ws`;

  const xvfb = Bun.spawn(
    ["Xvfb", "-displayfd", "1", "-screen", "0", `${width}x${height}x24`, "-nolisten", "tcp"],
    { stdout: "pipe", stderr: "ignore" },
  );
  running.push(xvfb);
  const display = new TextDecoder().decode((await xvfb.stdout.getReader().read()).value).trim();

  // Nothing else of this environment: tpui follows the folders and the daemon it names.
  const passed = ["PATH", "LLVM_PROFILE_FILE", "VK_DRIVER_FILES", "VK_ICD_FILENAMES"];
  const env = {
    ...Object.fromEntries(passed.flatMap((name) => (process.env[name] ? [[name, process.env[name]]] : []))),
    HOME: work,
    DISPLAY: `:${display}`,
    TPUI_SCRIPT: script,
    TPUI_SCRIPT_PROGRESS: "1",
    XDG_CONFIG_HOME: dir("config"),
    XDG_STATE_HOME: dir("state"),
    XDG_CACHE_HOME: dir("cache"),
    XDG_DATA_HOME: dir("data"),
    XDG_RUNTIME_DIR: dir("run"),
    PULSE_SERVER: "none",
    PIPEWIRE_REMOTE: "none",
    DBUS_SESSION_BUS_ADDRESS: "unix:path=/nonexistent",
  };
  const store = (path: string, value: unknown) => writeFileSync(join(work, path), JSON.stringify(value));
  dir("config/tpui");
  dir("state/tpui");
  store("config/tpui/config.json", {
    theme: "light",
    daemonUrl: url,
    density: "compact",
    nestedWorkspaces: true,
    showFpsHud: true,
    showCpuUse: true,
    betterPaseo: { enabled: true },
  });
  store("state/tpui/session.json", {
    window: { size: [width, height], maximized: false, fullscreen: false, focused: true, zoom: 1 },
    daemonUrl: url,
    view: "Conversation",
    yoloMode: true,
    sidebar: { shown: true, width: 311, grouping: "ByProject", collapsed: [], pinned: [], filter: "" },
    explorer: { shown: true, width: 512, tab: "Changes", cwd: project, diffMode: "Split" },
    sidebarSections: [false, false, true],
    tabs: Array.from({ length: 79 }, (_, i) => `a${i}`),
    selected: "a0",
    selectedWorkspace: "ws-0",
  });
  const seconds = script.split(",").reduce((sum, part) => sum + Number(part.split("=")[1]), 0);
  const startedAt = Date.now();
  const app = Bun.spawn([resolve(bin), "--url", url], {
    cwd: "/",
    env,
    stdout: "pipe",
    stderr: "pipe",
    timeout: (seconds * 6 + 120) * 1000,
  });
  running.push(app);
  let lastProgress = "";
  const stderrDone = (async () => {
    const decoder = new TextDecoder();
    let carry = "";
    for await (const chunk of app.stderr) {
      process.stderr.write(chunk);
      carry += decoder.decode(chunk, { stream: true });
      const lines = carry.split("\n");
      carry = lines.pop() ?? "";
      for (const line of lines) {
        if (line.startsWith("tpui-script:")) lastProgress = line;
      }
    }
    carry += decoder.decode();
    if (carry.startsWith("tpui-script:")) lastProgress = carry;
  })();
  const out = await new Response(app.stdout).text();
  await stderrDone;
  if ((await app.exited) !== 0) {
    const elapsed = ((Date.now() - startedAt) / 1000).toFixed(1);
    throw new Error(
      `tpui ended with ${app.exitCode ?? app.signalCode} after ${elapsed}s (last progress: ${lastProgress || "none"})`,
    );
  }
  const missing = JSON.parse(out).filter((part: { frames: number }) => part.frames === 0);
  if (missing.length) throw new Error(`no frames in ${missing.map((part: { part: string }) => part.part)}`);
  console.log(out);
} finally {
  for (const process of running.reverse()) process.kill();
  await Promise.all(running.map((process) => process.exited));
  rmSync(work, { recursive: true, force: true });
}
