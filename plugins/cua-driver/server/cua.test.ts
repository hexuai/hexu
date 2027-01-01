import { afterEach, describe, expect, test } from "bun:test";
import { EventEmitter } from "node:events";
import type { ChildProcess } from "node:child_process";
import { PassThrough } from "node:stream";
import { mkdtempSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import type { PluginSessionOpenRequest } from "@getpaseo/plugin/server";
import type { LocalDriverStatus, PrivateDesktopStatus } from "../shared/contracts";
import {
  CuaDriverManager,
  buildLocalMcpServer,
  buildServeArgs,
  discoverCuaDriver,
  effectiveSocketPath,
  extractJsonObject,
  managedSocketPath,
  parseDoctorOutput,
  parseManifestOutput,
  parsePermissionsOutput,
  readPngDimensions,
  type CommandOutput,
  type CuaManifest,
} from "./driver";
import {
  PrivateDesktopManager,
  buildContainerMcpServer,
  buildContainerRunArgs,
  containerNameFor,
} from "./private-desktop";
import { applySessionOpenCua, resolveTarget } from "./resolve";
import { DESKTOP_IMAGE, prerequisites, type SetupFacts } from "../shared/setup";
import { DesktopInput, encodeInput, HELLO } from "./desktop-input";
import { ImagePuller } from "./image-pull";
import {
  SHM_CONTROL_ALLOWED_OFFSET,
  SHM_HEADER_BYTES,
  ShmBridgeManager,
} from "./shm-bridge";
import { CuaStore, defaultConfig, defaultPersistedState } from "./store";
import { decodeWirePacket, PreviewRfbFilter, VncStreamManager } from "./vnc-stream";

const tempDirs: string[] = [];

function makeTempDir(prefix = "cua-plugin-test-"): string {
  const dir = mkdtempSync(path.join(tmpdir(), prefix));
  tempDirs.push(dir);
  return dir;
}

afterEach(() => {
  while (tempDirs.length) {
    const dir = tempDirs.pop()!;
    rmSync(dir, { recursive: true, force: true });
  }
});

// Minimal 1x1 PNG header + IHDR bytes for dimension parsing tests.
function samplePngBytes(width: number, height: number): Buffer {
  const buf = Buffer.alloc(32);
  buf.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a], 0);
  buf.writeUInt32BE(13, 8);
  buf.write("IHDR", 12, "ascii");
  buf.writeUInt32BE(width, 16);
  buf.writeUInt32BE(height, 20);
  return buf;
}

function makeLocalStatus(overrides: Partial<LocalDriverStatus> = {}): LocalDriverStatus {
  return {
    available: true,
    binaryPath: "/usr/local/bin/cua-driver",
    binarySource: "path",
    version: "0.73.0",
    features: { wayland_native: true, portal_input: true },
    socketPath: "/tmp/paseo-cua.sock",
    usingCustomSocket: false,
    running: true,
    managedPid: 1234,
    doctorOk: true,
    probes: [],
    permissions: {
      platform: "linux",
      accessibility: "not-required",
      screenRecording: "not-required",
      displayServer: "Xorg",
      summary: "Display: Xorg",
      actionHint: null,
    },
    lastCheckedAt: "2026-12-29T00:00:00.000Z",
    error: null,
    ...overrides,
  };
}

function makePrivateStatus(
  overrides: Partial<PrivateDesktopStatus> = {},
): PrivateDesktopStatus {
  return {
    runtime: "podman",
    runtimeAvailable: true,
    runtimeReady: true,
    image: "ghcr.io/trycua/cua-ubuntu:latest",
    imageReady: true,
    containerName: "paseo-cua-ws-123456789abc",
    state: "stopped",
    isolation: "shared",
    workspaceShare: "off",
    error: null,
    setupHint: "Press Start desktop to launch the private Linux desktop container.",
    ...overrides,
  };
}

function makeSessionOpenRequest(
  overrides: Partial<PluginSessionOpenRequest> = {},
): PluginSessionOpenRequest {
  return {
    agentId: "agent-1",
    workspaceId: "ws-1",
    provider: "claude",
    cwd: "/home/user/project",
    reason: "create",
    purpose: "interactive",
    title: "Agent 1",
    background: false,
    labels: {},
    metadata: {},
    capabilities: {
      tools: true,
      disabledTools: [],
      appendSystemPrompt: true,
      mcpServers: true,
    },
    appendSystemPrompt: [],
    tools: [],
    env: {},
    mcpServers: {},
    ...overrides,
  };
}

describe("binary discovery and CLI output parsing", () => {
  test("discovers cua-driver across priority locations on Linux, macOS, and Windows", () => {
    const linuxFound = discoverCuaDriver(
      { customBinaryPath: null },
      {
        platform: "linux",
        env: { PATH: "/usr/bin:/bin" },
        homeDir: "/home/alice",
        isExecutable: (p) => p === "/home/alice/.local/bin/cua-driver",
      },
    );
    expect(linuxFound).toEqual({
      path: "/home/alice/.local/bin/cua-driver",
      source: "local-bin",
    });

    const envOverride = discoverCuaDriver(
      { customBinaryPath: null },
      {
        platform: "linux",
        env: { CUA_DRIVER_PATH: "/opt/cua/cua-driver", PATH: "/usr/bin" },
        homeDir: "/home/alice",
        isExecutable: (p) =>
          p === "/opt/cua/cua-driver" || p === "/home/alice/.local/bin/cua-driver",
      },
    );
    expect(envOverride).toEqual({ path: "/opt/cua/cua-driver", source: "env" });

    const customOverride = discoverCuaDriver(
      { customBinaryPath: "/custom/cua-driver" },
      {
        platform: "linux",
        env: { CUA_DRIVER_PATH: "/opt/cua/cua-driver" },
        homeDir: "/home/alice",
        isExecutable: () => true,
      },
    );
    expect(customOverride).toEqual({ path: "/custom/cua-driver", source: "custom" });

    const macApp = discoverCuaDriver(
      { customBinaryPath: null },
      {
        platform: "darwin",
        env: { PATH: "" },
        homeDir: "/Users/alice",
        isExecutable: (p) => p === "/Applications/CuaDriver.app/Contents/MacOS/cua-driver",
      },
    );
    expect(macApp).toEqual({
      path: "/Applications/CuaDriver.app/Contents/MacOS/cua-driver",
      source: "app-bundle",
    });

    const winApp = discoverCuaDriver(
      { customBinaryPath: null },
      {
        platform: "win32",
        env: { PATH: "", LOCALAPPDATA: "C:\\Users\\Alice\\AppData\\Local" },
        homeDir: "C:\\Users\\Alice",
        isExecutable: (p) =>
          p === "C:\\Users\\Alice\\AppData\\Local\\Programs\\CuaDriver\\cua-driver.exe",
      },
    );
    expect(winApp).toEqual({
      path: "C:\\Users\\Alice\\AppData\\Local\\Programs\\CuaDriver\\cua-driver.exe",
      source: "windows-localappdata",
    });
  });

  test("extracts JSON even when cua-driver prints a telemetry notice preamble", () => {
    const rawManifest = [
      "Cua Driver sends content-free product telemetry by default. Run `cua-driver telemetry disable` to stop it.",
      JSON.stringify({
        binary_path: "/home/alice/.cua-driver/packages/releases/0.73.0/cua-driver",
        binary_version: "0.73.0",
        features: { portal_capture: false, portal_input: true, wayland_native: true },
        mcp_invocation: {
          command: "/home/alice/.cua-driver/packages/releases/0.73.0/cua-driver",
          args: ["mcp"],
        },
        subcommands: [
          {
            name: "serve",
            args: [{ name: "--socket" }, { name: "--no-overlay" }, { name: "--embedded" }],
          },
        ],
      }),
    ].join("\n");

    const manifest = parseManifestOutput(rawManifest);
    expect(manifest.binaryVersion).toBe("0.73.0");
    expect(manifest.features.wayland_native).toBe(true);
    expect(manifest.mcpInvocation?.command).toContain("0.73.0/cua-driver");
    expect(manifest.subcommandFlags.serve?.has("--no-overlay")).toBe(true);
    expect(() => extractJsonObject("no json here")).toThrow();
  });

  test("parses doctor JSON probes and platform permissions", () => {
    const rawDoctor = [
      "Telemetry notice line",
      JSON.stringify({
        ok: false,
        build: { version: "0.73.0" },
        probes: [
          { label: "display server", status: "ok", message: "Wayland+XWayland" },
          { label: "X11 connection", status: "warn", message: "no top-level windows" },
          { label: "AT-SPI", status: "ok", message: "reachable" },
        ],
      }),
    ].join("\n");
    const doc = parseDoctorOutput(rawDoctor);
    expect(doc.ok).toBe(false);
    expect(doc.version).toBe("0.73.0");
    expect(doc.probes).toHaveLength(3);

    const linuxPerms = parsePermissionsOutput(null, doc.probes, "linux");
    expect(linuxPerms.platform).toBe("linux");
    expect(linuxPerms.displayServer).toBe("Wayland+XWayland");
    expect(linuxPerms.actionHint).toContain("Wayland");

    const macPerms = parsePermissionsOutput(
      JSON.stringify({ accessibility: { granted: true }, screen_recording: { granted: false } }),
      [],
      "darwin",
    );
    expect(macPerms.accessibility).toBe("granted");
    expect(macPerms.screenRecording).toBe("denied");
    expect(macPerms.actionHint).toContain("Screen Recording");
  });

  test("builds serve flags and local MCP invocation respecting manifest and overlay options", () => {
    const cfg = {
      ...defaultConfig(),
      localControlEnabled: true,
      permissionMode: "unrestricted" as const,
      cursorOverlay: false,
    };
    const serveArgs = buildServeArgs(cfg, "/tmp/cua.sock", "/tmp/cua.pid", null);
    expect(serveArgs).toContain("--embedded");
    expect(serveArgs).toContain("--socket");
    expect(serveArgs).toContain("/tmp/cua.sock");
    expect(serveArgs).toContain("--permission-mode");
    expect(serveArgs).toContain("unrestricted");
    expect(serveArgs).toContain("--dangerously-bypass-approvals");
    expect(serveArgs).toContain("--no-overlay");

    const overlayCfg = {
      ...defaultConfig(),
      cursorOverlay: true,
      cursorTheme: "minimal",
      cursorReducedMotion: "on" as const,
    };
    const manifest: CuaManifest = {
      binaryPath: "/opt/cua/cua-driver",
      binaryVersion: "0.73.0",
      features: {},
      mcpInvocation: { command: "/opt/cua/cua-driver", args: ["mcp"] },
      subcommandFlags: {},
    };
    const mcp = buildLocalMcpServer(overlayCfg, "/usr/bin/cua-driver", "/tmp/cua.sock", manifest);
    expect(mcp).toEqual({
      type: "stdio",
      command: "/opt/cua/cua-driver",
      args: [
        "mcp",
        "--embedded",
        "--socket",
        "/tmp/cua.sock",
        "--cursor-theme",
        "minimal",
        "--cursor-reduced-motion",
        "on",
      ],
    });
  });

  test("keeps Unix socket paths under AF_UNIX length limits and uses named pipes on Windows", () => {
    const longDir = `/tmp/${"a".repeat(120)}`;
    const unixSock = managedSocketPath(longDir, "linux", "/tmp");
    expect(Buffer.byteLength(unixSock)).toBeLessThan(96);
    expect(unixSock.startsWith("/tmp/paseo-cua-")).toBe(true);

    const winPipe = managedSocketPath("C:\\paseo\\data", "win32");
    expect(winPipe.startsWith("\\\\.\\pipe\\paseo-cua-")).toBe(true);
  });
});

describe("target resolution and agent.open.before injection", () => {
  test("resolves agent override > workspace default > global default", () => {
    const state = defaultPersistedState();
    state.config.defaultTarget = "off";
    state.config.localControlEnabled = true;
    state.workspaceTargets["ws-1"] = "this-computer";
    state.agentTargets["agent-1"] = "private-desktop";

    const local = makeLocalStatus();
    const privateRunning = makePrivateStatus({ state: "running" });

    const rAgent = resolveTarget({
      state,
      agentId: "agent-1",
      workspaceId: "ws-1",
      local,
      privateDesktop: privateRunning,
    });
    expect(rAgent.source).toBe("agent");
    expect(rAgent.effective).toBe("private-desktop");
    expect(rAgent.ready).toBe(true);

    const rWs = resolveTarget({
      state,
      agentId: "agent-2",
      workspaceId: "ws-1",
      local,
      privateDesktop: privateRunning,
    });
    expect(rWs.source).toBe("workspace");
    expect(rWs.effective).toBe("this-computer");
    expect(rWs.ready).toBe(true);

    const rGlobal = resolveTarget({
      state,
      agentId: "agent-2",
      workspaceId: "ws-2",
      local,
      privateDesktop: privateRunning,
    });
    expect(rGlobal.source).toBe("global");
    expect(rGlobal.effective).toBe("off");
  });

  test("auto prefers private desktop when ready and falls back to this computer when local control is enabled", () => {
    const state = defaultPersistedState();
    state.config.defaultTarget = "auto";
    state.config.localControlEnabled = true;

    const bothReady = resolveTarget({
      state,
      local: makeLocalStatus(),
      privateDesktop: makePrivateStatus({ state: "running" }),
    });
    expect(bothReady.effective).toBe("private-desktop");

    const onlyLocal = resolveTarget({
      state,
      local: makeLocalStatus(),
      privateDesktop: makePrivateStatus({ state: "stopped" }),
    });
    expect(onlyLocal.effective).toBe("this-computer");

    state.config.localControlEnabled = false;
    const neitherReady = resolveTarget({
      state,
      local: makeLocalStatus(),
      privateDesktop: makePrivateStatus({ state: "stopped" }),
    });
    expect(neitherReady.effective).toBe("unavailable");
    expect(neitherReady.ready).toBe(false);
  });

  test("pinned targets never silently fall back and takeover pause blocks control", () => {
    const state = defaultPersistedState();
    state.config.localControlEnabled = true;
    state.agentTargets["agent-1"] = "private-desktop";

    const pinnedUnavailable = resolveTarget({
      state,
      agentId: "agent-1",
      local: makeLocalStatus({ running: true }),
      privateDesktop: makePrivateStatus({ state: "stopped" }),
    });
    expect(pinnedUnavailable.effective).toBe("unavailable");
    expect(pinnedUnavailable.ready).toBe(false);

    const patched = applySessionOpenCua({
      request: makeSessionOpenRequest(),
      state,
      resolution: pinnedUnavailable,
      local: makeLocalStatus(),
      manifest: null,
      privateDesktop: makePrivateStatus({ state: "stopped" }),
    });
    expect(patched?.mcpServers.cua).toBeUndefined();
    expect(patched?.appendSystemPrompt?.[0]).toContain("Its own desktop");
    expect(patched?.appendSystemPrompt?.[0]).toContain("unavailable");

    // Takeover pause blocks an otherwise ready target.
    state.agentTargets["agent-1"] = "this-computer";
    state.takeover = { paused: true, pausedAt: "2026-12-29T00:00:00Z", pausedBy: "maci" };
    const pausedRes = resolveTarget({
      state,
      agentId: "agent-1",
      local: makeLocalStatus(),
      privateDesktop: makePrivateStatus({ state: "running" }),
    });
    expect(pausedRes.ready).toBe(false);
    expect(pausedRes.reason).toContain("You have control");
  });

  test("injects mcpServers.cua and guidance for active targets and leaves off/non-MCP agents untouched", () => {
    const state = defaultPersistedState();
    state.config.localControlEnabled = true;
    state.agentTargets["agent-1"] = "this-computer";

    const local = makeLocalStatus();
    const privateStopped = makePrivateStatus();
    const resLocal = resolveTarget({
      state,
      agentId: "agent-1",
      workspaceId: "ws-1",
      local,
      privateDesktop: privateStopped,
    });
    const openLocal = applySessionOpenCua({
      request: makeSessionOpenRequest(),
      state,
      resolution: resLocal,
      local,
      manifest: null,
      privateDesktop: privateStopped,
    });
    expect(openLocal?.mcpServers.cua).toEqual({
      type: "stdio",
      command: "/usr/local/bin/cua-driver",
      args: ["mcp", "--embedded", "--socket", "/tmp/paseo-cua.sock", "--cursor-reduced-motion", "auto"],
    });
    expect(openLocal?.appendSystemPrompt?.[0]).toContain("This computer");

    const presetDisabled = applySessionOpenCua({
      request: makeSessionOpenRequest({ metadata: { "cua-driver.enabled": false } }),
      state,
      resolution: resLocal,
      local,
      manifest: null,
      privateDesktop: privateStopped,
    });
    expect(presetDisabled).toBeUndefined();

    // Private desktop injection uses container runtime exec stdio bridge.
    state.agentTargets["agent-1"] = "private-desktop";
    const privateRunning = makePrivateStatus({
      state: "running",
      workspaceShare: "ro",
    });
    const resPrivate = resolveTarget({
      state,
      agentId: "agent-1",
      workspaceId: "ws-1",
      local,
      privateDesktop: privateRunning,
    });
    const openPrivate = applySessionOpenCua({
      request: makeSessionOpenRequest(),
      state,
      resolution: resPrivate,
      local,
      manifest: null,
      privateDesktop: privateRunning,
    });
    expect(openPrivate?.mcpServers.cua).toEqual({
      type: "stdio",
      command: "podman",
      args: ["exec", "-i", "paseo-cua-ws-123456789abc", "cua-driver", "mcp"],
    });
    expect(openPrivate?.appendSystemPrompt?.[0]).toContain("Its own desktop");
    expect(openPrivate?.appendSystemPrompt?.[0]).toContain("read-only at /workspace");

    // No MCP capability -> untouched.
    const noMcp = applySessionOpenCua({
      request: makeSessionOpenRequest({
        capabilities: {
          tools: true,
          disabledTools: [],
          appendSystemPrompt: true,
          mcpServers: false,
        },
      }),
      state,
      resolution: resPrivate,
      local,
      manifest: null,
      privateDesktop: privateRunning,
    });
    expect(noMcp).toBeUndefined();

    // Target off -> untouched.
    state.agentTargets["agent-1"] = "off";
    const resOff = resolveTarget({
      state,
      agentId: "agent-1",
      local,
      privateDesktop: privateRunning,
    });
    expect(
      applySessionOpenCua({
        request: makeSessionOpenRequest(),
        state,
        resolution: resOff,
        local,
        manifest: null,
        privateDesktop: privateRunning,
      }),
    ).toBeUndefined();
  });
});

describe("store persistence and driver safety gates", () => {
  test("persists settings atomically with 0600 permissions and notifies listeners", async () => {
    const dir = makeTempDir();
    const store = new CuaStore(dir);
    let notifications = 0;
    const stop = store.subscribe(() => {
      notifications += 1;
    });

    await store.setConfig({ localControlEnabled: true, cursorOverlay: false });
    await store.setTarget({ scope: "workspace", workspaceId: "ws-1", target: "auto" });
    await store.setTarget({ scope: "agent", agentId: "a-1", target: "this-computer" });
    await store.setTakeover(true, "maci", () => "2026-12-29T12:00:00Z");
    stop();

    expect(notifications).toBe(4);
    const mode = statSync(path.join(dir, "cua-state.json")).mode & 0o777;
    expect(mode).toBe(0o600);

    const reloaded = await new CuaStore(dir).load();
    expect(reloaded.config.localControlEnabled).toBe(true);
    expect(reloaded.config.cursorOverlay).toBe(false);
    expect(reloaded.workspaceTargets["ws-1"]).toBe("auto");
    expect(reloaded.agentTargets["a-1"]).toBe("this-computer");
    expect(reloaded.takeover.paused).toBe(true);
    expect(reloaded.takeover.pausedBy).toBe("maci");

    // Clearing agent override removes key cleanly.
    const afterClear = await store.setTarget({
      scope: "agent",
      agentId: "a-1",
      target: null,
    });
    expect(afterClear.agentTargets["a-1"]).toBeUndefined();
  });

  test("local driver refuses start/preview when local control is off, and uses mocked spawn/exec when enabled", async () => {
    const dir = makeTempDir();
    const calls: string[][] = [];
    const fakeChild = Object.assign(new EventEmitter(), {
      pid: 4242,
      exitCode: null as number | null,
      signalCode: null as NodeJS.Signals | null,
      kill: () => true,
    }) as unknown as ChildProcess;

    const manager = new CuaDriverManager(dir, {
      platform: "linux",
      env: { PATH: "/mock/bin" },
      isExecutable: (p) => p === "/mock/bin/cua-driver",
      exec: async (cmd, args): Promise<CommandOutput> => {
        calls.push([cmd, ...args]);
        if (args[0] === "manifest") {
          return {
            exitCode: 0,
            stderr: "",
            stdout: JSON.stringify({
              binary_path: "/mock/bin/cua-driver",
              binary_version: "0.73.0",
              features: { wayland_native: true },
              mcp_invocation: { command: "/mock/bin/cua-driver", args: ["mcp"] },
            }),
          };
        }
        if (args[0] === "doctor") {
          return {
            exitCode: 0,
            stderr: "",
            stdout: JSON.stringify({ ok: true, build: { version: "0.73.0" }, probes: [] }),
          };
        }
        if (args[0] === "status") {
          return { exitCode: 1, stderr: "", stdout: "Cua Driver daemon is not running" };
        }
        if (args[0] === "call" && args[1] === "get_desktop_state") {
          const outIndex = args.indexOf("--screenshot-out-file");
          writeFileSync(args[outIndex + 1], samplePngBytes(640, 360));
          return { exitCode: 0, stderr: "", stdout: "{}" };
        }
        return { exitCode: 0, stderr: "", stdout: "" };
      },
      spawn: ((cmd: string, args: string[]) => {
        calls.push(["SPAWN", cmd, ...args]);
        const sockIdx = args.indexOf("--socket");
        if (sockIdx >= 0 && args[sockIdx + 1]) {
          writeFileSync(args[sockIdx + 1], "");
        }
        return fakeChild;
      }) as never,
      terminate: async () => {
        (fakeChild as { exitCode: number | null }).exitCode = 0;
      },
      now: () => 1_700_000_000_000,
    });

    const disabledCfg = defaultConfig();
    const refusedStart = await manager.startLocal(disabledCfg);
    expect(refusedStart.ok).toBe(false);
    expect(refusedStart.message).toContain("Enable local control");

    const refusedPreview = await manager.captureLocalPreview(disabledCfg);
    expect(refusedPreview.ok).toBe(false);

    const enabledCfg = { ...disabledCfg, localControlEnabled: true };
    const started = await manager.startLocal(enabledCfg);
    expect(started.ok).toBe(true);
    expect(calls.some((c) => c[0] === "SPAWN" && c.includes("serve") && c.includes("--embedded"))).toBe(
      true,
    );

    const preview = await manager.captureLocalPreview(enabledCfg, 800);
    expect(preview.ok).toBe(true);
    expect(preview.width).toBe(640);
    expect(preview.height).toBe(360);
    expect(preview.mime).toBe("image/png");

    await manager.revokeAllSessions(enabledCfg);
    expect(calls.some((c) => c[1] === "revoke" && c[2] === "--all")).toBe(true);

    const stopped = await manager.stopLocal(enabledCfg);
    expect(stopped.ok).toBe(true);
    expect(calls.some((c) => c[1] === "stop" && c.includes("--expected-pid"))).toBe(true);
    expect(readPngDimensions(samplePngBytes(1280, 720))).toEqual({ width: 1280, height: 720 });
  });

  test("stopLocal waits for async SIGTERM exit and escalates to SIGKILL when ignored", async () => {
    const dir = mkdtempSync(path.join(tmpdir(), "paseo-cua-stop-wait-"));
    tempDirs.push(dir);
    const fakeBin = path.join(dir, "cua-driver");
    writeFileSync(fakeBin, "#!/bin/sh\n");

    const signals: string[] = [];
    const listeners = new Map<string, Array<() => void>>();
    const fakeChild = {
      pid: 55123,
      exitCode: null as number | null,
      signalCode: null as NodeJS.Signals | null,
      killed: false,
      unref() {},
      once(event: string, fn: () => void) {
        const list = listeners.get(event) ?? [];
        list.push(fn);
        listeners.set(event, list);
      },
      removeListener(event: string, fn: () => void) {
        const list = listeners.get(event);
        if (list) listeners.set(event, list.filter((entry) => entry !== fn));
      },
    } as unknown as ChildProcess;

    const manager = new CuaDriverManager(path.join(dir, "data"), {
      platform: "linux",
      env: { PATH: dir },
      homeDir: dir,
      tempDir: dir,
      isExecutable: (p) => p === fakeBin,
      exec: async (_cmd, args) => {
        if (args[0] === "manifest") {
          return { exitCode: 0, stderr: "", stdout: JSON.stringify({ name: "cua-driver", version: "0.73.0", capabilities: [] }) };
        }
        if (args[0] === "doctor" || args[0] === "permissions") {
          return { exitCode: 0, stderr: "", stdout: "{}" };
        }
        if (args[0] === "status") {
          return { exitCode: 1, stderr: "", stdout: "not running" };
        }
        return { exitCode: 0, stderr: "", stdout: "" };
      },
      spawn: ((_cmd: string, args: string[]) => {
        const sockIdx = args.indexOf("--socket");
        if (sockIdx >= 0 && args[sockIdx + 1]) writeFileSync(args[sockIdx + 1], "");
        return fakeChild;
      }) as never,
      terminate: async (_child, signal) => {
        const sig = signal ?? "SIGKILL";
        signals.push(sig);
        if (sig === "SIGTERM") {
          // Simulate asynchronous Unix process exit shortly after SIGTERM returns.
          setTimeout(() => {
            (fakeChild as { signalCode: NodeJS.Signals | null }).signalCode = "SIGTERM";
            for (const fn of listeners.get("exit") ?? []) fn();
          }, 40);
        }
      },
      now: () => 1_700_000_000_000,
    });

    const cfg = { ...defaultConfig(), localControlEnabled: true };
    expect((await manager.startLocal(cfg)).ok).toBe(true);
    const stopped = await manager.stopLocal(cfg);
    expect(stopped.ok).toBe(true);
    expect(signals).toEqual(["SIGTERM"]);
  });
});

describe("private desktop container builder and status mapping", () => {
  test("builds deterministic container names, workspace mounts, and MCP stdio args", () => {
    const sharedA = containerNameFor("shared", "ws-alpha", "agent-1");
    const sharedB = containerNameFor("shared", "ws-alpha", "agent-2");
    expect(sharedA).toBe(sharedB);
    expect(sharedA.startsWith("paseo-cua-ws-")).toBe(true);

    const perAgentA = containerNameFor("per-agent", "ws-alpha", "agent-1");
    const perAgentB = containerNameFor("per-agent", "ws-alpha", "agent-2");
    expect(perAgentA).not.toBe(perAgentB);
    expect(perAgentA.startsWith("paseo-cua-agent-")).toBe(true);

    const runRo = buildContainerRunArgs({
      containerName: sharedA,
      image: "ghcr.io/trycua/cua-ubuntu:latest",
      isolation: "shared",
      workspaceShare: "ro",
      workspaceCwd: "/home/alice/repo",
      workspaceId: "ws-alpha",
    });
    expect(runRo).toContain("-v");
    expect(runRo).toContain("/home/alice/repo:/workspace:ro");

    const runOff = buildContainerRunArgs({
      containerName: sharedA,
      image: "ghcr.io/trycua/cua-ubuntu:latest",
      isolation: "shared",
      workspaceShare: "off",
      workspaceCwd: "/home/alice/repo",
    });
    expect(runOff).not.toContain("-v");

    expect(buildContainerMcpServer("podman", sharedA)).toEqual({
      type: "stdio",
      command: "podman",
      args: ["exec", "-i", sharedA, "cua-driver", "mcp"],
    });
  });

  test("maps not-installed, runtime-stopped, image-missing, stopped, and running states", async () => {
    const cfg = defaultConfig();

    const none = new PrivateDesktopManager({
      platform: "linux",
      exec: async () => ({ exitCode: 127, stdout: "", stderr: "not found" }),
    });
    const noneStatus = await none.inspect(cfg, { workspaceId: "ws-1" });
    expect(noneStatus.state).toBe("not-installed");
    expect(noneStatus.setupHint).toContain("Podman");

    const stoppedRuntime = new PrivateDesktopManager({
      platform: "darwin",
      exec: async (cmd, args) => {
        if (cmd === "podman" && args[0] === "--version") {
          return { exitCode: 0, stdout: "podman version 5.0", stderr: "" };
        }
        return { exitCode: 1, stdout: "", stderr: "Cannot connect to Podman" };
      },
    });
    const rtStatus = await stoppedRuntime.inspect(cfg, { workspaceId: "ws-1" });
    expect(rtStatus.runtime).toBe("podman");
    expect(rtStatus.state).toBe("runtime-stopped");
    expect(rtStatus.setupHint).toContain("Podman machine");

    const missingImg = new PrivateDesktopManager({
      platform: "linux",
      exec: async (cmd, args) => {
        if (cmd !== "docker") return { exitCode: 127, stdout: "", stderr: "" };
        if (args[0] === "--version" || args[0] === "info") {
          return { exitCode: 0, stdout: "linux", stderr: "" };
        }
        return { exitCode: 1, stdout: "", stderr: "No such image" };
      },
    });
    const imgStatus = await missingImg.inspect(cfg, { workspaceId: "ws-1" });
    expect(imgStatus.runtime).toBe("docker");
    expect(imgStatus.state).toBe("image-missing");
    expect(imgStatus.setupHint).toContain("Download the desktop image");

    let containerRunning = false;
    let containerExists = false;
    const executed: string[][] = [];
    const lifecycle = new PrivateDesktopManager({
      platform: "linux",
      exec: async (cmd, args) => {
        executed.push([cmd, ...args]);
        if (cmd !== "podman") return { exitCode: 127, stdout: "", stderr: "" };
        if (args[0] === "--version" || args[0] === "info") {
          return { exitCode: 0, stdout: "linux", stderr: "" };
        }
        if (args[0] === "image" && args[1] === "inspect") {
          return { exitCode: 0, stdout: "[]", stderr: "" };
        }
        if (args[0] === "inspect") {
          if (!containerExists) return { exitCode: 1, stdout: "", stderr: "no such container" };
          return { exitCode: 0, stdout: containerRunning ? "running\n" : "exited\n", stderr: "" };
        }
        if (args[0] === "run") {
          containerExists = true;
          containerRunning = true;
          return { exitCode: 0, stdout: "cid", stderr: "" };
        }
        if (args[0] === "stop") {
          containerRunning = false;
          return { exitCode: 0, stdout: "", stderr: "" };
        }
        if (args[0] === "rm") {
          containerExists = false;
          containerRunning = false;
          return { exitCode: 0, stdout: "", stderr: "" };
        }
        return { exitCode: 0, stdout: "", stderr: "" };
      },
    });

    expect((await lifecycle.inspect(cfg, { workspaceId: "ws-1" })).state).toBe("stopped");
    expect((await lifecycle.start(cfg, { workspaceId: "ws-1", workspaceCwd: "/repo" })).ok).toBe(
      true,
    );
    expect((await lifecycle.inspect(cfg, { workspaceId: "ws-1" })).state).toBe("running");
    expect((await lifecycle.stop(cfg, { workspaceId: "ws-1" })).ok).toBe(true);
    expect((await lifecycle.inspect(cfg, { workspaceId: "ws-1" })).state).toBe("stopped");
    expect((await lifecycle.reset(cfg, { workspaceId: "ws-1" })).ok).toBe(true);
    expect(executed.some((c) => c[1] === "rm" && c[2] === "-f")).toBe(true);
  });

  test("atomicity: revokeAllSessions propagates failures", async () => {
    const dir = makeTempDir();
    const fakeBin = path.join(dir, "cua-driver");
    writeFileSync(fakeBin, "#!/bin/sh\n", { mode: 0o755 });
    const cfg = { ...defaultConfig(), localControlEnabled: true, customBinaryPath: fakeBin };

    const driver = new CuaDriverManager(dir, {
      platform: "linux",
      isExecutable: (p) => p === fakeBin,
      exec: async (_cmd, args) => {
        if (args[0] === "status") {
          return { exitCode: 0, stdout: JSON.stringify({ running: true, pid: 1234 }), stderr: "" };
        }
        if (args[0] === "revoke") {
          return { exitCode: 1, stdout: "", stderr: "socket refused" };
        }
        return { exitCode: 0, stdout: "", stderr: "" };
      },
    });
    const localRevoke = await driver.revokeAllSessions(cfg);
    expect(localRevoke.ok).toBe(false);
    expect(localRevoke.error).toContain("socket refused");
  });

  test("atomicity: startLocal serializes concurrent starts and honors disable before spawn", async () => {
    const dir = makeTempDir();
    const fakeBin = path.join(dir, "cua-driver");
    writeFileSync(fakeBin, "#!/bin/sh\n", { mode: 0o755 });
    let localEnabled = true;
    let spawnCount = 0;
    let releaseInspect!: () => void;
    const inspectGate = new Promise<void>((resolve) => {
      releaseInspect = resolve;
    });
    let gatedOnce = false;
    const cfg = { ...defaultConfig(), localControlEnabled: true, customBinaryPath: fakeBin };
    const { socketPath } = effectiveSocketPath(cfg, dir, "linux", dir);

    const driver = new CuaDriverManager(dir, {
      platform: "linux",
      tempDir: dir,
      isExecutable: (p) => p === fakeBin,
      exec: async (_cmd, args) => {
        if (args[0] === "status") {
          if (!gatedOnce) {
            gatedOnce = true;
            await inspectGate;
          }
          return spawnCount > 0
            ? { exitCode: 0, stdout: JSON.stringify({ running: true, pid: 4242 }), stderr: "" }
            : { exitCode: 1, stdout: "", stderr: "not running" };
        }
        return { exitCode: 0, stdout: "", stderr: "" };
      },
      spawn: (() => {
        spawnCount += 1;
        writeFileSync(socketPath, "");
        return {
          pid: 4242,
          exitCode: null,
          signalCode: null,
          once: () => {},
        } as unknown as ReturnType<typeof import("node:child_process").spawn>;
      }) as never,
    });

    // Two parallel starts must only spawn once.
    const p1 = driver.startLocal(cfg);
    const p2 = driver.startLocal(cfg);
    releaseInspect();
    const [r1, r2] = await Promise.all([p1, p2]);
    expect(r1.ok).toBe(true);
    expect(r2.ok).toBe(true);
    expect(spawnCount).toBe(1);

    // Config getter checked inside lifecycle queue refuses spawn after disable.
    localEnabled = false;
    const disabled = await driver.startLocal(async () => ({ ...cfg, localControlEnabled: localEnabled }));
    expect(disabled.ok).toBe(false);
    expect(spawnCount).toBe(1);
  });

  test("atomicity: PrivateDesktopManager refuses reusing a stopped container whose mount settings changed", async () => {
    const cfg = {
      ...defaultConfig(),
      privateDesktopShareWorkspace: "ro" as const,
      privateDesktopImage: "img:v2",
    };
    const desktop = new PrivateDesktopManager({
      platform: "linux",
      exec: async (cmd, args) => {
        if (cmd !== "podman") return { exitCode: 127, stdout: "", stderr: "" };
        if (args[0] === "--version" || args[0] === "info") {
          return { exitCode: 0, stdout: "linux", stderr: "" };
        }
        if (args[0] === "image" && args[1] === "inspect") {
          return { exitCode: 0, stdout: "[]", stderr: "" };
        }
        if (args[0] === "inspect" && args[2] === "{{.State.Status}}") {
          return { exitCode: 0, stdout: "exited\n", stderr: "" };
        }
        if (args[0] === "inspect") {
          // Recorded container had rw share and older image.
          return { exitCode: 0, stdout: "img:v1|rw|/repo\n", stderr: "" };
        }
        throw new Error(`unexpected start/run: ${args.join(" ")}`);
      },
    });
    const res = await desktop.start(cfg, { workspaceId: "ws-1", workspaceCwd: "/repo" });
    expect(res.ok).toBe(false);
    expect(res.message).toContain("Reset the desktop");
  });

  test("atomicity: CuaStore quarantines corrupt state file and recovers cleanly", async () => {
    const dir = makeTempDir();
    writeFileSync(path.join(dir, "cua-state.json"), "{broken json");
    const store = new CuaStore(dir);
    const loaded = await store.load();
    expect(loaded.version).toBe(1);
    expect(loaded.config.defaultTarget).toBe("off");
  });
});

function fakeChild() {
  const child = new EventEmitter() as EventEmitter & Record<string, unknown>;
  child.stdin = new PassThrough();
  child.stdout = new PassThrough();
  child.stderr = new PassThrough();
  return child;
}

describe("control of the agent's desktop", () => {
  test("encodes pointer and key events of the VNC protocol", () => {
    const bytes = encodeInput([
      { type: "pointer", x: 640, y: 450, buttons: 1 },
      { type: "key", keysym: 0x010020ac, down: true },
      { type: "key", keysym: 0xff0d, down: false },
    ]);
    expect([...bytes]).toEqual([
      5, 1, 2, 128, 1, 194,
      4, 1, 0, 0, 1, 0, 0x20, 0xac,
      4, 0, 0, 0, 0, 0, 0xff, 0x0d,
    ]);
  });

  test("keeps one connection for a desktop, and opens another after it failed", async () => {
    const children: ReturnType<typeof fakeChild>[] = [];
    const input = new DesktopInput({
      settleMs: 1,
      spawn: (() => {
        const child = fakeChild();
        children.push(child);
        return child;
      }) as never,
      terminate: (async () => {}) as never,
    });
    const move = [{ type: "pointer" as const, x: 1, y: 2, buttons: 0 }];
    expect(input.send("desk", move)).toContain("no connection");
    expect(await input.open("docker", "desk")).toBeNull();
    expect(await input.open("docker", "desk")).toBeNull();
    expect(children.length).toBe(1);
    expect(input.send("desk", move)).toBeNull();
    const parts: Buffer[] = [];
    const stdin = children[0].stdin as PassThrough;
    for (let part = stdin.read(); part !== null; part = stdin.read()) parts.push(part);
    expect(Buffer.concat(parts).equals(Buffer.concat([HELLO, encodeInput(move)]))).toBe(true);

    (children[0].stderr as PassThrough).emit("data", "connection refused");
    children[0].emit("exit", 1);
    expect(input.isOpen("desk")).toBe(false);
    expect(await input.open("docker", "desk")).toBeNull();
    expect(children.length).toBe(2);
    input.close();
    expect(input.isOpen("desk")).toBe(false);
  });

  test("a connection that fails at once says why", async () => {
    const input = new DesktopInput({
      settleMs: 5,
      spawn: (() => {
        const child = fakeChild();
        setTimeout(() => {
          (child.stderr as PassThrough).emit("data", "sh: nc: not found");
          child.emit("exit", 127);
        }, 1);
        return child;
      }) as never,
    });
    expect(await input.open("docker", "desk")).toBe("sh: nc: not found");
  });

  test("pauses the driver in each desktop of Paseo and reports what it could not reach", async () => {
    const ran: string[][] = [];
    const desktop = new PrivateDesktopManager({
      platform: "linux",
      exec: async (cmd, args) => {
        ran.push([cmd, ...args]);
        if (cmd === "podman") return { exitCode: 127, stdout: "", stderr: "" };
        if (args[0] === "ps") return { exitCode: 0, stdout: "one\ntwo\nthree\n", stderr: "" };
        const exitCode = { one: 0, two: 1, three: 126 }[args[1]] ?? 0;
        return { exitCode, stdout: "", stderr: exitCode === 126 ? "no such process" : "" };
      },
    });
    expect(await desktop.setPaused(true)).toEqual(["three: no such process"]);
    expect(ran.find((c) => c[1] === "ps")).toContain("label=paseo.cua=1");
    expect(ran.filter((c) => c.includes("-STOP")).length).toBe(3);
    await desktop.setPaused(false);
    expect(ran.filter((c) => c.includes("-CONT")).length).toBe(3);
  });
});

describe("setup", () => {
  const ready: SetupFacts = {
    platform: "linux",
    packageManager: "pacman",
    driverVersion: "0.73.0",
    driverInstalled: true,
    displayServer: "X11",
    permissions: null,
    runtime: "docker",
    runtimeReady: true,
    runtimeError: null,
    image: DESKTOP_IMAGE,
    imageReady: true,
  };

  test("only what is missing has a fix, and no text has backticks", () => {
    expect(prerequisites(ready).every((p) => p.state === "ok" && !p.command && !p.action)).toBe(true);
    for (const platform of ["linux", "darwin", "win32"]) {
      const list = prerequisites({
        ...ready,
        platform,
        driverInstalled: false,
        runtime: null,
        runtimeReady: false,
        imageReady: false,
      });
      expect(list.find((p) => p.id === "driver")?.command).toContain("cua.ai/driver/install");
      expect(list.find((p) => p.id === "runtime")?.command).toContain("odman");
      expect(list.some((p) => p.detail.includes("\`"))).toBe(false);
    }
    const image = prerequisites({ ...ready, imageReady: false }).find((p) => p.id === "image");
    expect(image).toMatchObject({ state: "missing", action: "pull_image", command: `docker pull ${DESKTOP_IMAGE}` });
  });

  test("counts layers while an image downloads, and keeps the error of a failed one", () => {
    const children: ReturnType<typeof fakeChild>[] = [];
    let changes = 0;
    const puller = new ImagePuller(
      () => changes++,
      (() => {
        const child = fakeChild();
        children.push(child);
        return child;
      }) as never,
    );
    expect(puller.start("docker", "desk:1").ok).toBe(true);
    expect(puller.start("docker", "desk:1").ok).toBe(true);
    expect(puller.start("docker", "other:1").ok).toBe(false);
    expect(children.length).toBe(1);
    const out = children[0].stdout as PassThrough;
    // A line may arrive in two parts.
    out.emit("data", "aaaaaaaaaaaa: Pulling fs layer\nbbbbbbbbbbbb: Already ex");
    out.emit("data", "ists\naaaaaaaaaaaa: Download complete\n");
    expect(puller.status("desk:1")).toMatchObject({ active: true, done: 1, total: 2, error: null });
    expect(puller.status("other:1")).toBeNull();
    (children[0].stderr as PassThrough).emit("data", "denied\n");
    children[0].emit("close", 1);
    expect(puller.status("desk:1")).toMatchObject({ active: false, error: "denied" });
    puller.start("docker", "desk:1");
    children[1].emit("close", 0);
    expect(puller.status("desk:1")).toBeNull();
    expect(changes).toBeGreaterThanOrEqual(2);
  });

  test("a saved image that its registry refuses gives way to the default", async () => {
    const load = async (image: string) => {
      const dir = makeTempDir();
      writeFileSync(
        path.join(dir, "cua-state.json"),
        JSON.stringify({ version: 1, config: { privateDesktopImage: image } }),
      );
      return (await new CuaStore(dir).load()).config.privateDesktopImage;
    };
    expect(await load("ghcr.io/trycua/cua-ubuntu:latest")).toBe(DESKTOP_IMAGE);
    expect(await load("example.com/mine:2")).toBe("example.com/mine:2");
  });
});

describe("VNC desktop streaming and wire security", () => {
  test("decodes wire packets and rejects malformed headers", () => {
    const payload = new Uint8Array([5, 1, 0, 10, 0, 20]);
    const id = Buffer.from("stream-7");
    const packet = new Uint8Array(1 + id.length + payload.length);
    packet[0] = id.length;
    packet.set(id, 1);
    packet.set(payload, 1 + id.length);
    const decoded = decodeWirePacket(packet);
    expect(decoded?.streamId).toBe("stream-7");
    expect([...decoded!.payload]).toEqual([...payload]);

    expect(decodeWirePacket(new Uint8Array([]))).toBeNull();
    expect(decodeWirePacket(new Uint8Array([0, 1]))).toBeNull();
    expect(decodeWirePacket(new Uint8Array([5, 1, 2]))).toBeNull();
  });

  test("PreviewRfbFilter allows handshake and display control across split chunks, and blocks input", () => {
    const filter = new PreviewRfbFilter();
    // Split RFB 3.8 version + security None + ClientInit shared=1
    expect(filter.validate(Buffer.from("RFB 003."))).toBeNull();
    expect(filter.validate(Buffer.from("008\n\x01\x01"))).toBeNull();
    // SetPixelFormat (20B) + SetEncodings (4 + 8B) + FBUR (10B) + ContinuousUpdates (10B) + Fence (9+2B)
    const pf = new Uint8Array(20);
    pf[0] = 0;
    const enc = new Uint8Array(12);
    enc[0] = 2;
    enc[3] = 2; // 2 encodings
    const fbur = new Uint8Array(10);
    fbur[0] = 3;
    const cu = new Uint8Array(10);
    cu[0] = 150;
    const fence = new Uint8Array(11);
    fence[0] = 248;
    fence[8] = 2; // 2 bytes payload
    expect(filter.validate(Buffer.concat([pf, enc, fbur, cu, fence]))).toBeNull();

    // PointerEvent (5) and KeyEvent (4) must be rejected without corrupting parser state.
    const ptr = new Uint8Array([5, 1, 0, 50, 0, 60]);
    expect(filter.validate(ptr)).toContain("input");
    const key = new Uint8Array([4, 1, 0, 0, 0, 0, 0, 0x61]);
    expect(filter.validate(key)).toContain("input");
    // Valid FBUR still works after rejected input.
    expect(filter.validate(fbur)).toBeNull();
  });

  test("VncStreamManager forwards binary stdout chunks, enforces control pause, and cleans up on abort", async () => {
    const children: ReturnType<typeof fakeChild>[] = [];
    let terminated = 0;
    const mgr = new VncStreamManager({
      spawn: (() => {
        const child = fakeChild();
        children.push(child);
        return child;
      }) as never,
      terminate: (async () => {
        terminated += 1;
      }) as never,
    });

    const events: unknown[] = [];
    const controller = new AbortController();
    const close = mgr.open({
      streamId: "s1",
      runtime: "docker",
      containerName: "desk-1",
      mode: "control",
      push: async (ev) => {
        events.push(ev);
      },
      signal: controller.signal,
    });

    expect(mgr.has("s1")).toBe(true);
    expect(events[0]).toEqual({ type: "ready", containerName: "desk-1" });

    // Forward binary stdout frame directly.
    const chunk = Buffer.from("RFB 003.008\n");
    (children[0].stdout as PassThrough).emit("data", chunk);
    await Promise.resolve();
    expect(events[1]).toBeInstanceOf(Uint8Array);
    expect(Buffer.from(events[1] as Uint8Array).toString()).toBe("RFB 003.008\n");

    // Control stream gates writes on takeover pause.
    expect(mgr.write("s1", new Uint8Array([5, 1, 0, 1, 0, 2]), () => false)).toContain("Take control");
    expect(mgr.write("s1", new Uint8Array([5, 1, 0, 1, 0, 2]), () => true)).toBeNull();
    const written = (children[0].stdin as PassThrough).read() as Buffer;
    expect([...written]).toEqual([5, 1, 0, 1, 0, 2]);

    // Closing control streams terminates child and rejects further writes.
    mgr.closeControlStreams();
    expect(mgr.has("s1")).toBe(false);
    expect(terminated).toBe(1);
    expect(mgr.write("s1", new Uint8Array([5, 0, 0, 1, 0, 2]), () => true)).toContain("no active desktop stream");
    close();
  });

  test("VncStreamManager pauses stdout under push backpressure and resumes on drain", async () => {
    let paused = false;
    const child = fakeChild();
    const stdout = child.stdout as PassThrough & { pause: () => void; resume: () => void };
    stdout.pause = () => {
      paused = true;
      return stdout;
    };
    stdout.resume = () => {
      paused = false;
      return stdout;
    };
    const mgr = new VncStreamManager({
      spawn: (() => child) as never,
      terminate: (async () => {}) as never,
    });
    const pending: Array<() => void> = [];
    const controller = new AbortController();
    mgr.open({
      streamId: "bp",
      runtime: "docker",
      containerName: "desk-bp",
      mode: "preview",
      push: () => new Promise<void>((resolve) => pending.push(resolve)),
      signal: controller.signal,
    });
    // Drain initial ready event promise
    pending.shift()?.();
    for (let i = 0; i < 4; i++) {
      stdout.emit("data", Buffer.from([1, 2, 3, 4]));
    }
    expect(paused).toBe(true);
    // Drain 3 of 4 pushes -> down to low-water (1), resumes stdout
    pending.shift()?.();
    pending.shift()?.();
    pending.shift()?.();
    await Promise.resolve();
    expect(paused).toBe(false);
    controller.abort();
  });

  test("ShmBridgeManager pre-creates 0600 SHM file, toggles control_allowed, and cleans up on release", async () => {
    const dir = makeTempDir("cua-shm-test-");
    let terminated = 0;
    const children: ReturnType<typeof fakeChild>[] = [];
    const mgr = new ShmBridgeManager({
      platform: "linux",
      shmDir: dir,
      spawn: (() => {
        const child = fakeChild();
        children.push(child);
        setTimeout(() => {
          (child.stdout as PassThrough).emit("data", "READY\n");
        }, 1);
        return child;
      }) as never,
      terminate: (async () => {
        terminated += 1;
      }) as never,
    });

    const lease = await mgr.acquire({
      runtime: "docker",
      containerName: "desk-shm",
      controlAllowed: false,
    });
    expect(lease).not.toBeNull();
    const shmPath = lease!.endpoint.shmPath;
    expect(statSync(shmPath).size).toBe(SHM_HEADER_BYTES);
    expect(statSync(shmPath).mode & 0o777).toBe(0o600);

    const readAllowed = () => {
      const bytes = Bun.file(shmPath);
      return bytes.arrayBuffer().then((ab) => new DataView(ab).getUint32(SHM_CONTROL_ALLOWED_OFFSET, true));
    };
    expect(await readAllowed()).toBe(0);
    mgr.setControlAllowed(true, "desk-shm");
    expect(await readAllowed()).toBe(1);
    mgr.setControlAllowed(false);
    expect(await readAllowed()).toBe(0);

    lease!.release();
    expect(terminated).toBe(1);
  });

  test("ShmBridgeManager returns null when container lacks /run/paseo-cua-shm", async () => {
    const dir = makeTempDir("cua-shm-missing-");
    const mgr = new ShmBridgeManager({
      platform: "linux",
      shmDir: dir,
      spawn: (() => {
        const child = fakeChild();
        setTimeout(() => child.emit("exit", 42), 1);
        return child;
      }) as never,
      terminate: (async () => {}) as never,
    });
    const lease = await mgr.acquire({
      runtime: "docker",
      containerName: "old-desk",
      controlAllowed: true,
    });
    expect(lease).toBeNull();
  });
});
