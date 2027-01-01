import { afterEach, describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { schema } from "./cli.ts";
import {
  buildDaemonStatusDetail,
  computeLinuxTiming,
  detectServiceStatus,
  formatBytes,
  formatCpuSeconds,
  formatLocalTimestamp,
  formatStatusText,
  formatUptime,
  healthUrlForListen,
  installationMismatch,
  parseLinuxBootTime,
  parseLinuxProcStat,
  parseLinuxProcStatus,
  parseLinuxUptime,
  parseMacOsPsOutput,
  parsePsDurationSeconds,
  parsePsLstart,
  parseWindowsProcessOutput,
  probeDaemonHealth,
  readReleaseVersion,
} from "./status.ts";
import { STANDARD_PASEO_NOTICE } from "../native/hexu-ui/standard-paseo.ts";
import type { StatusReport } from "./status.ts";

test("hexu and hexu-ui read the same plain-text Standard Paseo warning", () => {
  const source = readFileSync(new URL("../native/hexu-ui/standard-paseo.ts", import.meta.url), "utf8");
  const parts = source.split("`");
  expect(parts).toHaveLength(3);
  expect(parts[1].replace(/\r\n/g, "\n")).toBe(STANDARD_PASEO_NOTICE);
  expect(STANDARD_PASEO_NOTICE).toContain("Reverse port forwarding");
  expect(STANDARD_PASEO_NOTICE).toContain("Conversations, workspaces, terminals and themes");
});

test("Doctor explains a different installation and how to switch without forcing a restart", () => {
  const prefix = "/home/me/.local";
  const old = prefix + "/hexu/opt/hexu/v1/paseo-daemon";
  const text = installationMismatch(prefix, old, false);
  expect(text).toContain(old);
  expect(text).toContain("prefix " + prefix);
  expect(text).toContain(join(prefix, "opt", "hexu"));
  expect(text).toContain("hexu start");
  expect(text).not.toContain("--force");
  expect(installationMismatch(prefix, null, true)).toContain("desktop app");
});

const tempDirs: string[] = [];

afterEach(() => {
  while (tempDirs.length > 0) {
    rmSync(tempDirs.pop()!, { recursive: true, force: true });
  }
});

function makeTempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), "hexu-status-test-"));
  tempDirs.push(dir);
  return dir;
}

describe("formatting helpers", () => {
  test("formatUptime handles seconds, minutes, hours, days, and invalid inputs", () => {
    expect(formatUptime(-5)).toBe("0s");
    expect(formatUptime(Number.NaN)).toBe("0s");
    expect(formatUptime(0)).toBe("0s");
    expect(formatUptime(45)).toBe("45s");
    expect(formatUptime(60)).toBe("1m 0s");
    expect(formatUptime(125)).toBe("2m 5s");
    expect(formatUptime(13_330)).toBe("3h 42m 10s");
    expect(formatUptime(90_061)).toBe("1d 1h 1m");
    expect(formatUptime(2 * 86_400 + 3 * 3_600 + 4 * 60 + 59)).toBe("2d 3h 4m");
  });

  test("formatLocalTimestamp formats valid dates and rejects invalid strings", () => {
    const formatted = formatLocalTimestamp("2026-12-29T15:30:00.000Z");
    expect(formatted).toMatch(/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}$/);
    expect(formatLocalTimestamp("not-a-date")).toBeNull();
  });

  test("formatBytes and formatCpuSeconds format compact units", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(48 * 1024)).toBe("48 KB");
    expect(formatBytes(14.4 * 1024 * 1024)).toBe("14.4 MB");
    expect(formatBytes(152_043_520)).toBe("145 MB");
    expect(formatBytes(1.5 * 1024 ** 3)).toBe("1.5 GB");

    expect(formatCpuSeconds(0)).toBe("0.0s");
    expect(formatCpuSeconds(15.52)).toBe("15.5s");
    expect(formatCpuSeconds(280.5)).toBe("4m 40s");
    expect(formatCpuSeconds(3_725)).toBe("1h 2m 5s");
  });
});

describe("Linux /proc parsers", () => {
  test("parseLinuxProcStat parses standard lines and comm with spaces or parentheses", () => {
    const real =
      "318914 (paseo-daemon) S 1297 318914 318914 0 -1 4194304 26177 1143351055 24373 4715654 " +
      "1204 348 3917347 519684 16 -4 5 0 22899967 4972437504 3092 18446744073709551615";
    const parsed = parseLinuxProcStat(real);
    expect(parsed).toEqual({
      comm: "paseo-daemon",
      state: "S",
      utimeTicks: 1204,
      stimeTicks: 348,
      threads: 5,
      startTimeTicks: 22899967,
    });

    const tricky =
      "42 (paseo (worker) 1) R 1 42 42 0 -1 0 0 0 0 0 500 250 0 0 20 0 12 0 10000 0 0";
    const trickyParsed = parseLinuxProcStat(tricky);
    expect(trickyParsed?.comm).toBe("paseo (worker) 1");
    expect(trickyParsed?.state).toBe("R");
    expect(trickyParsed?.utimeTicks).toBe(500);
    expect(trickyParsed?.stimeTicks).toBe(250);
    expect(trickyParsed?.threads).toBe(12);
    expect(trickyParsed?.startTimeTicks).toBe(10000);

    expect(parseLinuxProcStat("malformed")).toBeNull();
    expect(parseLinuxProcStat("1 (short) S 0 1")).toBeNull();
  });

  test("parseLinuxProcStatus parses VmRSS, VmSwap, and Threads", () => {
    const status = [
      "Name:\tpaseo-daemon",
      "State:\tS (sleeping)",
      "Pid:\t318914",
      "VmRSS:\t   14772 kB",
      "VmSwap:\t    2520 kB",
      "Threads:\t5",
    ].join("\n");
    expect(parseLinuxProcStatus(status)).toEqual({
      rssBytes: 14772 * 1024,
      swapBytes: 2520 * 1024,
      threads: 5,
    });
    expect(parseLinuxProcStatus("Name:\tminimal\n")).toEqual({
      rssBytes: null,
      swapBytes: null,
      threads: null,
    });
  });

  test("parseLinuxUptime, parseLinuxBootTime, and computeLinuxTiming", () => {
    const uptime = parseLinuxUptime("263690.09 3082028.56\n");
    const btime = parseLinuxBootTime("cpu  10 20 30\nbtime 1798308551\nprocesses 123\n");
    expect(uptime).toBeCloseTo(263690.09, 2);
    expect(btime).toBe(1798308551);

    const timing = computeLinuxTiming(22899967, uptime, btime, 1798572241000, 100);
    expect(timing.uptimeSeconds).toBe(34690);
    expect(timing.startedAt).toBe("2026-12-29T09:45:50.670Z");

    // Fallback when /proc/uptime is missing but btime is available.
    const fromBtimeOnly = computeLinuxTiming(1000, null, 1700000000, 1700000100000, 100);
    expect(fromBtimeOnly.uptimeSeconds).toBe(90);
    expect(fromBtimeOnly.startedAt).toBe(new Date(1700000010 * 1000).toISOString());

    // Fallback when btime is missing but /proc/uptime is available.
    const fromUptimeOnly = computeLinuxTiming(500, 100.5, null, 1700000100000, 100);
    expect(fromUptimeOnly.uptimeSeconds).toBe(95);
    expect(fromUptimeOnly.startedAt).toBe(new Date(1700000100000 - 95_000).toISOString());
  });
});

describe("macOS ps and Windows process parsers", () => {
  test("parsePsDurationSeconds handles mm:ss, hh:mm:ss, dd-hh:mm:ss, and fractional seconds", () => {
    expect(parsePsDurationSeconds("05:23")).toBe(323);
    expect(parsePsDurationSeconds("03:42:10")).toBe(13_330);
    expect(parsePsDurationSeconds("2-04:15:09")).toBe(2 * 86_400 + 4 * 3_600 + 15 * 60 + 9);
    expect(parsePsDurationSeconds("0:15.48")).toBeCloseTo(15.48, 2);
    expect(parsePsDurationSeconds("12:34.56")).toBeCloseTo(754.56, 2);
    expect(parsePsDurationSeconds("bad")).toBeNull();
  });

  test("parsePsLstart and parseMacOsPsOutput parse macOS ps lines", () => {
    const iso = parsePsLstart("Tue Dec 29 09:45:50 2026");
    expect(iso).not.toBeNull();
    const expected = new Date(2026, 11, 29, 9, 45, 50).toISOString();
    expect(iso).toBe(expected);
    expect(parsePsLstart("not a timestamp")).toBeNull();

    const parsed = parseMacOsPsOutput("  03:42:10  148480  01:12.35 Tue Dec 29 09:45:50 2026\n");
    expect(parsed).toEqual({
      uptimeSeconds: 13_330,
      startedAt: expected,
      rssBytes: 148480 * 1024,
      swapBytes: null,
      cpuSeconds: 72.35,
      threads: null,
      openFds: null,
    });
    expect(parseMacOsPsOutput("")).toBeNull();
  });

  test("parseWindowsProcessOutput parses pipe-delimited telemetry", () => {
    const nowMs = Date.parse("2026-12-29T18:00:00.000Z");
    const parsed = parseWindowsProcessOutput(
      "2026-12-29T15:30:00.0000000Z|152043520|42.75|14|C:\\Users\\me\\.local\\opt\\hexu\\paseo-daemon.exe\r\n",
      nowMs,
    );
    expect(parsed).toEqual({
      uptimeSeconds: 9_000,
      startedAt: "2026-12-29T15:30:00.000Z",
      rssBytes: 152043520,
      swapBytes: null,
      cpuSeconds: 42.75,
      threads: 14,
      openFds: null,
      executable: "C:\\Users\\me\\.local\\opt\\hexu\\paseo-daemon.exe",
    });
  });
});

describe("health probing", () => {
  test("healthUrlForListen resolves TCP variants and skips Unix sockets", () => {
    expect(healthUrlForListen("127.0.0.1:6767")).toBe("http://127.0.0.1:6767/api/health");
    expect(healthUrlForListen("0.0.0.0:6767")).toBe("http://127.0.0.1:6767/api/health");
    expect(healthUrlForListen("[::]:6767")).toBe("http://[::1]:6767/api/health");
    expect(healthUrlForListen("[::1]:6767")).toBe("http://[::1]:6767/api/health");
    expect(healthUrlForListen("http://127.0.0.1:6770")).toBe("http://127.0.0.1:6770/api/health");
    expect(healthUrlForListen("https://127.0.0.1:6770")).toBe("https://127.0.0.1:6770/api/health");
    expect(healthUrlForListen("/run/user/1000/paseo.sock")).toBeNull();
    expect(healthUrlForListen("unix:/tmp/paseo.sock")).toBeNull();
    for (const invalid of ["[::1]:65536", "localhost:0", "localhost/path:80", "http://user:pass@host:8080"]) {
      expect(healthUrlForListen(invalid)).toBeNull();
    }
    expect(healthUrlForListen(null)).toBeNull();
  });

  test("probeDaemonHealth distinguishes healthy, HTTP error, timeout, and not_ready", async () => {
    expect(await probeDaemonHealth(null)).toEqual({ status: "not_ready", latencyMs: null, error: null });

    const okFetch = (async () =>
      new Response(JSON.stringify({ status: "ok", timestamp: "2026-12-29T18:00:00Z" }), { status: 200 })) as unknown as typeof fetch;
    const ok = await probeDaemonHealth("127.0.0.1:6767", undefined, 250, okFetch);
    expect(ok.status).toBe("healthy");
    expect(ok.error).toBeNull();
    expect(typeof ok.latencyMs).toBe("number");

    const errFetch = (async () => new Response("unavailable", { status: 503 })) as unknown as typeof fetch;
    const bad = await probeDaemonHealth("127.0.0.1:6767", undefined, 250, errFetch);
    expect(bad.status).toBe("unresponsive");
    expect(bad.error).toBe("HTTP 503");

    const slowFetch = (async (_url: unknown, init?: RequestInit) =>
      new Promise<Response>((_resolve, reject) => {
        init?.signal?.addEventListener("abort", () => {
          const err = new Error("aborted");
          err.name = "AbortError";
          reject(err);
        });
      })) as unknown as typeof fetch;
    const timedOut = await probeDaemonHealth("127.0.0.1:6767", undefined, 40, slowFetch);
    expect(timedOut.status).toBe("unresponsive");
    expect(timedOut.error).toBe("timeout");

    // HTTPS endpoint with live RPC fallback does not report false unresponsive.
    const tlsFailFetch = (async () => {
      throw new Error("self signed certificate");
    }) as unknown as typeof fetch;
    const tlsOk = await probeDaemonHealth("https://127.0.0.1:6767", "reachable", 100, tlsFailFetch);
    expect(tlsOk.status).toBe("healthy");

    // Unix socket falls back to RPC reachability.
    expect(await probeDaemonHealth("/run/user/1000/paseo.sock", "reachable")).toEqual({
      status: "healthy",
      latencyMs: null,
      error: null,
    });
    expect(await probeDaemonHealth("/run/user/1000/paseo.sock", "unreachable")).toEqual({
      status: "unresponsive",
      latencyMs: null,
      error: "unreachable",
    });
  });
});

describe("buildDaemonStatusDetail, service detection, and text formatting", () => {
  test("stopped state preserves legacy keys and nulls telemetry fields", async () => {
    const detail = await buildDaemonStatusDetail(
      { running: false, pid: null, listen: null, limits: null },
      { pid: null, listen: null },
    );
    expect(detail.running).toBe(false);
    expect(detail.pid).toBeNull();
    expect(detail.listen).toBeNull();
    expect(detail.limits).toBeNull();
    expect(detail.status).toBe("stopped");
    expect(detail.uptime_seconds).toBeNull();
    expect(detail.started_at).toBeNull();
    expect(detail.rss_bytes).toBeNull();
  });

  test("running state aggregates supervisor and worker metrics and formats readable text", async () => {
    const nowMs = Date.parse("2026-12-29T19:12:10.000Z");
    const detail = await buildDaemonStatusDetail(
      {
        running: true,
        pid: 100,
        listen: "127.0.0.1:6767",
        limits: {
          group: "hexu-100",
          memory_bytes: 16 * 1024 ** 3,
          memory_used_bytes: 512 * 1024 ** 2,
          swap_bytes: 0,
          cpu_cores: 4,
          tasks: 4096,
          process_memory_bytes: null,
          workspaces_active: 2,
          workspaces_memory_bytes: 128 * 1024 ** 2,
        },
      },
      {
        pid: 100,
        workerPid: 200,
        listen: "127.0.0.1:6767",
        startedAt: "2026-12-29T15:30:00.000Z",
        daemonVersion: "0.23.0",
        serverId: "srv_test123",
        hostname: "devbox",
        connectedDaemon: "reachable",
        relay: { enabled: true, state: "connected", connectedClientCount: 1 },
        providers: [
          { provider: "claude", available: true },
          { provider: "codex", available: false },
        ],
      },
      {
        nowMs,
        inspectProcess: (pid) =>
          pid === 100
            ? {
                uptimeSeconds: 13_330,
                startedAt: "2026-12-29T15:30:00.000Z",
                rssBytes: 20 * 1024 ** 2,
                swapBytes: 1024 ** 2,
                cpuSeconds: 5.25,
                threads: 4,
                openFds: 20,
              }
            : {
                uptimeSeconds: 13_328,
                startedAt: "2026-12-29T15:30:02.000Z",
                rssBytes: 200 * 1024 ** 2,
                swapBytes: 0,
                cpuSeconds: 30.5,
                threads: 16,
                openFds: 65,
              },
        resolveExecutable: () => "/home/me/.local/opt/hexu/paseo-0.23.0/paseo-daemon",
        probeHealth: async () => ({ status: "healthy", latencyMs: 4, error: null }),
      },
    );

    expect(detail.status).toBe("healthy");
    expect(detail.uptime_seconds).toBe(13_330);
    expect(detail.started_at).toBe("2026-12-29T15:30:00.000Z");
    expect(detail.rss_bytes).toBe(220 * 1024 ** 2);
    expect(detail.swap_bytes).toBe(1024 ** 2);
    expect(detail.cpu_seconds).toBe(35.75);
    expect(detail.threads).toBe(20);
    expect(detail.open_fds).toBe(85);
    expect(detail.providers_available).toBe(1);
    expect(detail.providers_total).toBe(2);
    expect(detail.relay_state).toBe("connected");

    const report: StatusReport = {
      hexu_version: "hexu-v1.0.0",
      hexu_ui_tag: "hexu-ui-v1.0.1",
      tag: "v0.23.0-hexu-12",
      version: "0.23.0",
      path: "/home/me/.local/opt/hexu/paseo-0.23.0-porffor-linux-x64",
      link: "/home/me/.local/bin/hexud",
      link_target: "/home/me/.local/opt/hexu/current/hexud",
      hexu_ui: "/home/me/.local/opt/hexu/current/hexu-ui",
      home: "/home/me/.paseo",
      configured_endpoint: "127.0.0.1:6767",
      service: { manager: "systemd", unit: "paseo.service", enabled: "enabled", active: "active" },
      daemon: detail,
    };
    const text = formatStatusText(report, { prefix: "/home/me/.local", uiDisplay: "/home/me/.local/bin/hexu-ui" });
    expect(text).toContain("hexu: hexu-v1.0.0");
    expect(text).toContain("hexu-ui: hexu-ui-v1.0.1 in /home/me/.local/bin/hexu-ui");
    expect(text).toContain("hexud: v0.23.0-hexu-12");
    expect(text).toContain("daemon: running (healthy, 4ms), PID 100 (worker 200), listening on 127.0.0.1:6767");
    expect(text).toContain("version: 0.23.0 (srv_test123, devbox)");
    expect(text).toContain("uptime: 3h 42m 10s (since ");
    expect(text).toContain("resources: RSS 220 MB, swap 1.0 MB, CPU 35.8s, 20 threads, 85 FDs");
    expect(text).toContain("executable: /home/me/.local/opt/hexu/paseo-0.23.0/paseo-daemon");
    expect(text).toContain("runtime: 1/2 providers available, relay connected");
    expect(text).toContain("limits: memory 512M of 16.0G, swap 0, 4 cores, 4096 tasks, 2 workspaces (128M) (hexu-100)");
    expect(text).toContain("service: paseo.service (systemd, enabled, active)");
    expect(text).toContain("home: /home/me/.paseo\n");
    expect(formatStatusText(report, { prefix: "/home/me/.local", homeLink: "/home/me/.hexu/paseo" })).toContain(
      "home: /home/me/.paseo (linked as /home/me/.hexu/paseo)\n",
    );
    expect(text).not.toContain(STANDARD_PASEO_NOTICE);
    const format = (executable: string | null, running = true) =>
      formatStatusText({ ...report, daemon: { ...detail, executable, running } }, { prefix: "/home/me/.local" });
    for (const path of ["/usr/bin/node", "C:\\Program Files\\nodejs\\node.exe", "/usr/bin/paseo"]) {
      expect(format(path)).toContain(STANDARD_PASEO_NOTICE);
    }
    expect(format("/usr/bin/node", false)).not.toContain(STANDARD_PASEO_NOTICE);
    expect(format(null)).not.toContain(STANDARD_PASEO_NOTICE);
    expect(format("/usr/bin/hexud")).not.toContain(STANDARD_PASEO_NOTICE);
    expect(format("/usr/bin/bun")).not.toContain(STANDARD_PASEO_NOTICE);
    const unmanaged = formatStatusText({ ...report, path: null, daemon: null }, {
      prefix: "/home/me/.local", unmanagedExecutable: "/usr/bin/node",
    });
    expect(unmanaged).toContain(STANDARD_PASEO_NOTICE);
  });

  test("falls back to reply.startedAt when OS metrics are unavailable and formats unresponsive & stopped states", async () => {
    const nowMs = Date.parse("2026-12-29T16:00:00.000Z");
    const unresponsive = await buildDaemonStatusDetail(
      { running: true, pid: 555, listen: "127.0.0.1:6767", limits: null },
      { pid: 555, listen: "127.0.0.1:6767", startedAt: "2026-12-29T15:00:00.000Z" },
      {
        nowMs,
        inspectProcess: () => null,
        resolveExecutable: () => null,
        probeHealth: async () => ({ status: "unresponsive", latencyMs: 250, error: "timeout" }),
      },
    );
    expect(unresponsive.status).toBe("unresponsive");
    expect(unresponsive.uptime_seconds).toBe(3600);
    expect(unresponsive.started_at).toBe("2026-12-29T15:00:00.000Z");

    const unresponsiveText = formatStatusText(
      {
        hexu_version: "v0.23.0-hexu-12",
        tag: "v0.23.0-hexu-12",
        version: "0.23.0",
        path: "/opt/paseo",
        link: "/bin/hexud",
        link_target: "/opt/paseo/hexud",
        hexu_ui: null,
        home: "/home/me/.paseo",
        configured_endpoint: "127.0.0.1:6767",
        service: null,
        daemon: unresponsive,
      },
      { prefix: "/home/me/.local" },
    );
    expect(unresponsiveText).toContain("daemon: running (unresponsive: timeout), PID 555, listening on 127.0.0.1:6767");
    expect(unresponsiveText).toContain("uptime: 1h 0m 0s");

    const stopped = await buildDaemonStatusDetail(
      { running: false, pid: null, listen: null, limits: null },
      { pid: null, listen: null },
    );
    const stoppedText = formatStatusText(
      {
        hexu_version: "v0.23.0-hexu-12",
        tag: "v0.23.0-hexu-12",
        version: "0.23.0",
        path: "/opt/paseo",
        link: "/bin/hexud",
        link_target: "/opt/paseo/hexud",
        hexu_ui: null,
        home: "/home/me/.paseo",
        configured_endpoint: "127.0.0.1:6767",
        service: { manager: "systemd", unit: "paseo.service", enabled: "enabled", active: "inactive" },
        daemon: stopped,
      },
      { prefix: "/home/me/.local" },
    );
    expect(stoppedText).toContain("daemon: stopped (configured endpoint 127.0.0.1:6767)");
    expect(stoppedText).toContain("service: paseo.service (systemd, enabled, inactive)");
  });

  test("detectServiceStatus reads Linux systemd user units and macOS LaunchAgents", () => {
    const root = makeTempDir();
    const xdg = join(root, "xdg");
    const unitDir = join(xdg, "systemd", "user");
    mkdirSync(unitDir, { recursive: true });
    writeFileSync(join(unitDir, "paseo.service"), "[Unit]\nDescription=Paseo\n");

    const detectLinux = () => detectServiceStatus({
      platform: "linux",
      homeDir: root,
      xdgConfigHome: xdg,
      systemdRunning: true,
      runCommand: (_cmd, args) => ({
        status: 0,
        stdout: args.includes("is-enabled") ? "enabled\n" : "inactive\n",
      }),
    });
    expect(detectLinux()).toEqual({
      manager: "systemd",
      unit: "paseo.service",
      enabled: "enabled",
      active: "inactive",
    });
    // paseo.service is reported only while there is no hexu.service.
    writeFileSync(join(unitDir, "hexu.service"), "[Unit]\nDescription=hexu daemon\n");
    expect(detectLinux()?.unit).toBe("hexu.service");

    const macDir = join(root, "Library", "LaunchAgents");
    mkdirSync(macDir, { recursive: true });
    writeFileSync(join(macDir, "sh.paseo.daemon.plist"), "<plist/>");
    const macSvc = detectServiceStatus({ platform: "darwin", homeDir: root });
    expect(macSvc).toEqual({
      manager: "launchd",
      unit: "sh.paseo.daemon.plist",
      enabled: "configured",
      active: null,
    });
    writeFileSync(join(macDir, "ai.hexu.service.plist"), "<plist/>");
    expect(detectServiceStatus({ platform: "darwin", homeDir: root })?.unit).toBe("ai.hexu.service.plist");
  });

  test("readReleaseVersion reads package.json and hexu schema status exposes new fields", () => {
    const dir = makeTempDir();
    writeFileSync(join(dir, "package.json"), JSON.stringify({ version: "0.23.0" }));
    expect(readReleaseVersion(dir)).toBe("0.23.0");
    expect(readReleaseVersion(null)).toBeNull();

    const doc = schema(["status"]) as {
      commands: Array<{
        name: string;
        output_fields: Array<{ name: string; fields?: Array<{ name: string }> }>;
      }>;
    };
    const statusCmd = doc.commands.find((c) => c.name === "status");
    expect(statusCmd).toBeDefined();
    const topFields = statusCmd!.output_fields.map((f) => f.name);
    expect(topFields).toContain("hexu_version");
    expect(topFields).toContain("hexu_ui_tag");
    expect(topFields).toContain("home");
    expect(topFields).toContain("configured_endpoint");
    expect(topFields).toContain("service");
    const daemonField = statusCmd!.output_fields.find((f) => f.name === "daemon");
    const daemonFieldNames = (daemonField?.fields ?? []).map((f) => f.name);
    expect(daemonFieldNames).toContain("running");
    expect(daemonFieldNames).toContain("pid");
    expect(daemonFieldNames).toContain("listen");
    expect(daemonFieldNames).toContain("limits");
    expect(daemonFieldNames).toContain("status");
    expect(daemonFieldNames).toContain("uptime_seconds");
    expect(daemonFieldNames).toContain("started_at");
    expect(daemonFieldNames).toContain("rss_bytes");
    expect(daemonFieldNames).toContain("cpu_seconds");
    expect(daemonFieldNames).toContain("health_latency_ms");
  });
});
