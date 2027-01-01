import { afterEach, describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import contribute from "../index.server";
import { controlCua, cuaStatusSchema, getStatus, managerSummary } from "../shared/contracts";
import {
  TAILREMOTE_RELEASES_URL,
  TAILREMOTE_SYSTEMD_UNIT,
  TailRemoteManager,
  checkTailRemoteSupport,
  discoverTailRemoteBinary,
  parseTailRemoteStatusOutput,
  redactSensitiveText,
  validateTailRemoteUrl,
  type TailRemoteExecResult,
} from "./tailremote";

const tempDirs: string[] = [];

afterEach(() => {
  while (tempDirs.length > 0) {
    rmSync(tempDirs.pop()!, { recursive: true, force: true });
  }
});

describe("TailRemote platform support detection", () => {
  test("supports Linux Wayland via WAYLAND_DISPLAY or XDG_SESSION_TYPE", () => {
    expect(
      checkTailRemoteSupport("linux", "x64", { WAYLAND_DISPLAY: "wayland-0" }),
    ).toEqual({ supported: true, unsupportedReason: null });

    expect(
      checkTailRemoteSupport("linux", "arm64", { XDG_SESSION_TYPE: "wayland" }),
    ).toEqual({ supported: true, unsupportedReason: null });
  });

  test("rejects Linux X11-only sessions and unsupported Linux architectures", () => {
    const x11 = checkTailRemoteSupport("linux", "x64", {
      DISPLAY: ":0",
      XDG_SESSION_TYPE: "x11",
    });
    expect(x11.supported).toBe(false);
    expect(x11.unsupportedReason).toContain("Wayland");

    const badArch = checkTailRemoteSupport("linux", "ia32", {
      WAYLAND_DISPLAY: "wayland-0",
    });
    expect(badArch.supported).toBe(false);
    expect(badArch.unsupportedReason).toContain("x64 or arm64");
  });

  test("supports macOS arm64 and rejects macOS x64", () => {
    expect(checkTailRemoteSupport("darwin", "arm64", {})).toEqual({
      supported: true,
      unsupportedReason: null,
    });

    const intelMac = checkTailRemoteSupport("darwin", "x64", {});
    expect(intelMac.supported).toBe(false);
    expect(intelMac.unsupportedReason).toContain("arm64");
  });

  test("supports Windows x64 and rejects non-x64 Windows", () => {
    expect(checkTailRemoteSupport("win32", "x64", {})).toEqual({
      supported: true,
      unsupportedReason: null,
    });

    const armWin = checkTailRemoteSupport("win32", "arm64", {});
    expect(armWin.supported).toBe(false);
    expect(armWin.unsupportedReason).toContain("x64");
  });
});

describe("TailRemote binary discovery", () => {
  test("finds tailremote on PATH and standard macOS, Windows, and Linux paths", () => {
    expect(
      discoverTailRemoteBinary({
        platform: "linux",
        env: { PATH: "/usr/local/bin:/usr/bin" },
        homeDir: "/home/alice",
        isExecutable: (p) => p === "/usr/local/bin/tailremote",
      }),
    ).toBe("/usr/local/bin/tailremote");

    expect(
      discoverTailRemoteBinary({
        platform: "darwin",
        env: { PATH: "" },
        homeDir: "/Users/alice",
        isExecutable: (p) =>
          p === "/Applications/TailRemote.app/Contents/MacOS/TailRemote",
      }),
    ).toBe("/Applications/TailRemote.app/Contents/MacOS/TailRemote");

    expect(
      discoverTailRemoteBinary({
        platform: "win32",
        env: {
          PATH: "",
          LOCALAPPDATA: "C:\\Users\\Alice\\AppData\\Local",
        },
        homeDir: "C:\\Users\\Alice",
        isExecutable: (p) =>
          p === "C:\\Users\\Alice\\AppData\\Local\\TailRemote\\TailRemote.exe",
      }),
    ).toBe("C:\\Users\\Alice\\AppData\\Local\\TailRemote\\TailRemote.exe");

    expect(
      discoverTailRemoteBinary({
        platform: "win32",
        env: {
          PATH: "",
          LOCALAPPDATA: "C:\\Users\\Alice\\AppData\\Local",
          ProgramFiles: "C:\\Program Files",
        },
        homeDir: "C:\\Users\\Alice",
        isExecutable: (p) =>
          p === "C:\\Program Files\\TailRemote\\TailRemote.exe",
      }),
    ).toBe("C:\\Program Files\\TailRemote\\TailRemote.exe");
  });

  test("returns null cleanly when binary is missing or executable check throws", () => {
    expect(
      discoverTailRemoteBinary({
        platform: "linux",
        env: { PATH: "/usr/bin" },
        homeDir: "/home/alice",
        isExecutable: () => false,
      }),
    ).toBeNull();

    expect(
      discoverTailRemoteBinary({
        platform: "linux",
        env: { PATH: "/usr/bin" },
        homeDir: "/home/alice",
        isExecutable: () => {
          throw new Error("EACCES");
        },
      }),
    ).toBeNull();
  });
});

describe("TailRemote URL validation, status parsing, and token redaction", () => {
  test("validates only http and https viewer URLs", () => {
    expect(validateTailRemoteUrl("https://host.tail1234.ts.net:7443")).toBe(
      "https://host.tail1234.ts.net:7443",
    );
    expect(validateTailRemoteUrl("http://192.168.1.42:7443/?token=abc123")).toBe(
      "http://192.168.1.42:7443/?token=abc123",
    );
    expect(validateTailRemoteUrl("javascript:alert(1)")).toBeNull();
    expect(validateTailRemoteUrl("file:///etc/passwd")).toBeNull();
    expect(validateTailRemoteUrl("ws://192.168.1.42:7443")).toBeNull();
    expect(validateTailRemoteUrl("data:text/html,<h1>x</h1>")).toBeNull();
    expect(validateTailRemoteUrl("not-a-url")).toBeNull();
    expect(validateTailRemoteUrl("https://host.ts.net:7443\nX: 1")).toBeNull();
  });

  test("parses running Tailscale URL output (including secondary Direct flag)", () => {
    const parsed = parseTailRemoteStatusOutput({
      exitCode: 0,
      stderr: "",
      stdout: [
        "Version: 2.3.0",
        "Host: macOS",
        "Status: Ready",
        "URL: https://studio-mac.tail9876.ts.net:7443",
        "Direct: enabled",
        "Sessions: none",
      ].join("\n"),
    });
    expect(parsed).toMatchObject({
      running: true,
      mode: "tailscale",
      url: "https://studio-mac.tail9876.ts.net:7443",
      error: null,
    });
  });

  test("parses running Direct LAN URL with query token", () => {
    const parsed = parseTailRemoteStatusOutput({
      exitCode: 0,
      stderr: "",
      stdout: [
        "Status: Running",
        "Mode: Direct (LAN)",
        "URL: http://192.168.1.55:7443/?token=live_secret_token_42",
      ].join("\n"),
    });
    expect(parsed).toMatchObject({
      running: true,
      mode: "direct",
      url: "http://192.168.1.55:7443/?token=live_secret_token_42",
      error: null,
    });
  });

  test("parses stopped states cleanly without error", () => {
    expect(
      parseTailRemoteStatusOutput({
        exitCode: 0,
        stderr: "",
        stdout: "Status: Stopped\nURL: https://stale.ts.net:7443\n",
      }),
    ).toMatchObject({
      running: false,
      mode: null,
      url: null,
      error: null,
    });

    expect(
      parseTailRemoteStatusOutput({
        exitCode: 1,
        stderr: "TailRemote host is not running",
        stdout: "",
      }),
    ).toMatchObject({
      running: false,
      mode: null,
      url: null,
      error: null,
    });
  });

  test("handles malformed output, timeout, and unsupported URL schemes defensively", () => {
    const malformed = parseTailRemoteStatusOutput({
      exitCode: 0,
      stderr: "",
      stdout: "unexpected binary blob without key value lines",
    });
    expect(malformed.running).toBe(false);
    expect(malformed.url).toBeNull();
    expect(malformed.error).toContain("Could not parse");

    const timedOut = parseTailRemoteStatusOutput({
      exitCode: 1,
      stderr: "",
      stdout: "",
      timedOut: true,
    });
    expect(timedOut.running).toBe(false);
    expect(timedOut.error).toContain("Timed out");

    const badScheme = parseTailRemoteStatusOutput({
      exitCode: 0,
      stderr: "",
      stdout: "Status: Running\nURL: javascript:alert(1)\n",
    });
    expect(badScheme.running).toBe(true);
    expect(badScheme.url).toBeNull();
    expect(badScheme.error).toContain("unsupported viewer URL");
  });

  test("redacts query tokens and auth tokens in logs and error strings", () => {
    const raw =
      "connect failed for http://192.168.1.55:7443/?token=mySuperSecret123&foo=bar Token: otherSecret Bearer thirdSecret";
    const redacted = redactSensitiveText(raw);
    expect(redacted).not.toContain("mySuperSecret123");
    expect(redacted).not.toContain("otherSecret");
    expect(redacted).not.toContain("thirdSecret");
    expect(redacted).toContain("?token=[REDACTED]&foo=bar");
    expect(redacted).toContain("Token: [REDACTED]");
    expect(redacted).toContain("Bearer [REDACTED]");
  });
});

describe("TailRemoteManager inspect, caching, lifecycle, and log redaction", () => {
  test("skips probing on unsupported hosts and returns missing status when binary is absent", async () => {
    let execCount = 0;
    const x11Manager = new TailRemoteManager({
      platform: "linux",
      arch: "x64",
      env: { DISPLAY: ":0", XDG_SESSION_TYPE: "x11", PATH: "/usr/bin" },
      isExecutable: (p) => p === "/usr/bin/tailremote",
      exec: async () => {
        execCount += 1;
        return { exitCode: 0, stdout: "", stderr: "" };
      },
    });
    const x11Status = await x11Manager.inspect();
    expect(x11Status).toEqual({
      supported: false,
      unsupportedReason:
        "TailRemote on Linux requires a Wayland session; using Paseo VNC stream instead.",
      installed: true,
      running: false,
      mode: null,
      url: null,
      binaryPath: "/usr/bin/tailremote",
      error: null,
    });
    expect(execCount).toBe(0);

    const missingManager = new TailRemoteManager({
      platform: "darwin",
      arch: "arm64",
      env: { PATH: "/usr/bin" },
      isExecutable: () => false,
      exec: async () => {
        execCount += 1;
        return { exitCode: 0, stdout: "", stderr: "" };
      },
    });
    const missingStatus = await missingManager.inspect();
    expect(missingStatus).toEqual({
      supported: true,
      unsupportedReason: null,
      installed: false,
      running: false,
      mode: null,
      url: null,
      binaryPath: null,
      error: null,
    });
    expect(execCount).toBe(0);

    const startMissing = await missingManager.start();
    expect(startMissing.ok).toBe(false);
    expect(startMissing.message).toContain(TAILREMOTE_RELEASES_URL);
  });

  test("caches status briefly and bypasses cache on forceRefresh / invalidateCache", async () => {
    let nowMs = 1_000_000;
    let calls = 0;
    const manager = new TailRemoteManager({
      platform: "darwin",
      arch: "arm64",
      env: { PATH: "/opt/homebrew/bin" },
      isExecutable: (p) => p === "/opt/homebrew/bin/tailremote",
      now: () => nowMs,
      cacheTtlMs: 5_000,
      exec: async (_cmd, args): Promise<TailRemoteExecResult> => {
        expect(args).toEqual(["status"]);
        calls += 1;
        return {
          exitCode: 0,
          stderr: "",
          stdout:
            calls === 1
              ? "Status: Stopped\n"
              : "Status: Ready\nURL: https://mini.tail1234.ts.net:7443\n",
        };
      },
    });

    const first = await manager.inspect(false);
    expect(first.running).toBe(false);
    expect(calls).toBe(1);

    // Within 5s TTL -> served from cache.
    nowMs += 2_000;
    const cached = await manager.inspect(false);
    expect(cached.running).toBe(false);
    expect(calls).toBe(1);

    // Force refresh -> bypasses cache immediately.
    const refreshed = await manager.inspect(true);
    expect(refreshed.running).toBe(true);
    expect(refreshed.mode).toBe("tailscale");
    expect(refreshed.url).toBe("https://mini.tail1234.ts.net:7443");
    expect(calls).toBe(2);

    // After TTL expires -> probes again.
    nowMs += 6_000;
    await manager.inspect(false);
    expect(calls).toBe(3);
  });

  test("uses systemctl --user on Linux without sudo and falls back to tailremote start/stop", async () => {
    const executed: string[][] = [];
    let running = false;

    const systemdManager = new TailRemoteManager({
      platform: "linux",
      arch: "x64",
      env: {
        WAYLAND_DISPLAY: "wayland-0",
        PATH: "/usr/bin:/usr/local/bin",
      },
      isExecutable: (p) =>
        p === "/usr/bin/systemctl" || p === "/usr/local/bin/tailremote",
      exec: async (cmd, args): Promise<TailRemoteExecResult> => {
        executed.push([cmd, ...args]);
        expect(cmd).not.toBe("sudo");
        expect(args).not.toContain("sudo");
        if (cmd === "/usr/bin/systemctl" && args[1] === "start") {
          running = true;
          return { exitCode: 0, stdout: "", stderr: "" };
        }
        if (cmd === "/usr/bin/systemctl" && args[1] === "stop") {
          running = false;
          return { exitCode: 0, stdout: "", stderr: "" };
        }
        if (cmd === "/usr/local/bin/tailremote" && args[0] === "status") {
          return running
            ? {
                exitCode: 0,
                stdout: "Status: Running\nURL: https://linux-box.ts.net:7443\n",
                stderr: "",
              }
            : { exitCode: 1, stdout: "", stderr: "not running" };
        }
        return { exitCode: 1, stdout: "", stderr: "unexpected" };
      },
    });

    const started = await systemdManager.start();
    expect(started.ok).toBe(true);
    expect(started.status.running).toBe(true);
    expect(started.status.url).toBe("https://linux-box.ts.net:7443");
    expect(executed[0]).toEqual([
      "/usr/bin/systemctl",
      "--user",
      "start",
      TAILREMOTE_SYSTEMD_UNIT,
    ]);

    const stopped = await systemdManager.stop();
    expect(stopped.ok).toBe(true);
    expect(stopped.status.running).toBe(false);
    expect(executed.some((c) => c[0] === "/usr/bin/systemctl" && c[2] === "stop")).toBe(
      true,
    );

    // Fallback when user systemd unit is unavailable: falls back to `tailremote start`.
    const fallbackCalls: string[][] = [];
    let fallbackRunning = false;
    const fallbackManager = new TailRemoteManager({
      platform: "linux",
      arch: "x64",
      env: { WAYLAND_DISPLAY: "wayland-0", PATH: "/usr/bin:/usr/local/bin" },
      isExecutable: (p) =>
        p === "/usr/bin/systemctl" || p === "/usr/local/bin/tailremote",
      exec: async (cmd, args): Promise<TailRemoteExecResult> => {
        fallbackCalls.push([cmd, ...args]);
        if (cmd === "/usr/bin/systemctl") {
          return {
            exitCode: 5,
            stdout: "",
            stderr: "Unit tailremote-host.service not found.",
          };
        }
        if (cmd === "/usr/local/bin/tailremote" && args[0] === "start") {
          fallbackRunning = true;
          return { exitCode: 0, stdout: "Started", stderr: "" };
        }
        if (cmd === "/usr/local/bin/tailremote" && args[0] === "status") {
          return fallbackRunning
            ? {
                exitCode: 0,
                stdout: "Status: Running\nMode: Direct\nURL: http://10.0.0.5:7443/?token=t1\n",
                stderr: "",
              }
            : { exitCode: 1, stdout: "", stderr: "stopped" };
        }
        return { exitCode: 0, stdout: "", stderr: "" };
      },
    });

    const fallbackStart = await fallbackManager.start();
    expect(fallbackStart.ok).toBe(true);
    expect(fallbackStart.status.running).toBe(true);
    expect(fallbackStart.status.mode).toBe("direct");
    expect(fallbackCalls[0]).toEqual([
      "/usr/bin/systemctl",
      "--user",
      "start",
      TAILREMOTE_SYSTEMD_UNIT,
    ]);
    expect(fallbackCalls[1]).toEqual(["/usr/local/bin/tailremote", "start"]);
  });

  test("never logs raw ?token= query values on status errors or start failures", async () => {
    const logs: string[] = [];
    const secret = "ultra_secret_token_987654";

    const manager = new TailRemoteManager({
      platform: "win32",
      arch: "x64",
      env: { PATH: "C:\\Tools" },
      isExecutable: (p) => p === "C:\\Tools\\tailremote.exe",
      log: (msg) => logs.push(msg),
      exec: async (_cmd, args): Promise<TailRemoteExecResult> => {
        if (args[0] === "start") {
          return {
            exitCode: 1,
            stdout: "",
            stderr: `Failed to bind http://192.168.1.99:7443/?token=${secret}`,
          };
        }
        return {
          exitCode: 2,
          stdout: "",
          stderr: `Probe error at http://192.168.1.99:7443/?token=${secret}&v=1`,
        };
      },
    });

    const status = await manager.inspect(true);
    expect(status.running).toBe(false);
    expect(status.error).toContain("?token=[REDACTED]");
    expect(status.error).not.toContain(secret);

    const startRes = await manager.start();
    expect(startRes.ok).toBe(false);
    expect(startRes.message).toContain("?token=[REDACTED]");
    expect(startRes.message).not.toContain(secret);

    expect(logs.length).toBeGreaterThan(0);
    for (const line of logs) {
      expect(line).not.toContain(secret);
      expect(line).toContain("[REDACTED]");
    }
  });
});

describe("cua-driver RPC wiring for TailRemote actions and status", () => {
  test("wires tailremote status, control actions, and sanitized managerSummary", async () => {
    const dataDir = mkdtempSync(path.join(tmpdir(), "cua-tailremote-rpc-"));
    tempDirs.push(dataDir);

    const handlers = new Map<
      string,
      (input: unknown, ctx: unknown) => Promise<unknown>
    >();
    const dispose = contribute({
      host: { id: "host", label: "Host" },
      dataDir,
      paseo: { workspaces: { ref: () => ({ refresh: async () => null }) } },
      handle(
        contract: { name: string },
        handler: (input: unknown, ctx: unknown) => Promise<unknown>,
      ) {
        handlers.set(contract.name, handler);
      },
      addHook: () => () => {},
    } as unknown as PluginServerContext);

    const rpcCtx = {
      account: { id: "acct-1", label: "Tester" },
      paseo: { workspaces: { ref: () => ({ refresh: async () => null }) } },
    };

    try {
      const statusRaw = await handlers.get(getStatus.name)!({}, rpcCtx);
      const parsedStatus = cuaStatusSchema.parse(statusRaw);
      expect(parsedStatus.tailremote).toBeDefined();
      expect(typeof parsedStatus.tailremote?.supported).toBe("boolean");
      expect(typeof parsedStatus.tailremote?.installed).toBe("boolean");
      expect(typeof parsedStatus.tailremote?.running).toBe("boolean");

      const refreshRaw = await handlers.get(controlCua.name)!(
        { action: "tailremote_refresh" },
        rpcCtx,
      );
      const parsedRefresh = controlCua.output.parse(refreshRaw);
      expect(parsedRefresh.ok).toBe(true);
      expect(parsedRefresh.status.tailremote).toBeDefined();

      // Verify start/stop action schemas are registered and return valid CuaStatus
      const startRaw = await handlers.get(controlCua.name)!(
        { action: "tailremote_start" },
        rpcCtx,
      );
      const parsedStart = controlCua.output.parse(startRaw);
      expect(parsedStart.status.tailremote).toBeDefined();

      const stopRaw = await handlers.get(controlCua.name)!(
        { action: "tailremote_stop" },
        rpcCtx,
      );
      const parsedStop = controlCua.output.parse(stopRaw);
      expect(parsedStop.status.tailremote).toBeDefined();

      const summaryRaw = await handlers.get(managerSummary.name)!({}, rpcCtx);
      const parsedSummary = managerSummary.output.parse(summaryRaw);
      expect(parsedSummary.summary).toMatchObject({
        tailremoteSupported: expect.any(Boolean),
        tailremoteInstalled: expect.any(Boolean),
        tailremoteRunning: expect.any(Boolean),
      });
      expect(parsedSummary.summary).not.toHaveProperty("tailremoteUrl");
      expect(parsedSummary.summary).not.toHaveProperty("url");
      expect(parsedSummary.summary).not.toHaveProperty("binaryPath");
    } finally {
      dispose();
    }
  });
});
