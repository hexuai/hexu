// Optional check of `hexu doctor`: what computer use needs on this host.
// Kept compatible with Porffor's native Node subset.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, join } from "node:path";
import { DESKTOP_IMAGE, packageManagers, prerequisites } from "../plugins/cua-driver/shared/setup.ts";
import type { Prerequisite, SetupFacts } from "../plugins/cua-driver/shared/setup.ts";

export interface Ran {
  code: number;
  stdout: string;
  stderr: string;
}

export interface ComputerUseHost {
  platform: string;
  env: Record<string, string | undefined>;
  home: string;
  exists(path: string): boolean;
  run(command: string, args: string[]): Ran;
}

const HOST: ComputerUseHost = {
  platform: process.platform,
  env: process.env,
  home: homedir(),
  exists: existsSync,
  run(command, args) {
    const ran = spawnSync(command, args, { encoding: "utf8", timeout: 5000 });
    return { code: ran.error ? 127 : (ran.status ?? 1), stdout: ran.stdout ?? "", stderr: ran.stderr ?? "" };
  },
};

function find(host: ComputerUseHost, name: string, extra: string[] = []): string | null {
  const names = host.platform === "win32" ? [`${name}.exe`, `${name}.cmd`] : [name];
  for (const dir of [...(host.env.PATH ?? host.env.Path ?? "").split(delimiter), ...extra]) {
    if (dir === "") continue;
    for (const file of names) if (host.exists(join(dir, file))) return join(dir, file);
  }
  return null;
}

export function computerUsePrerequisites(host: ComputerUseHost = HOST): Prerequisite[] {
  const { platform, env } = host;
  const custom = env.CUA_DRIVER_PATH;
  const driver = custom && host.exists(custom) ? custom : find(host, "cua-driver", [join(host.home, ".local", "bin")]);
  const version = driver === null ? null : (/\d+\.\d+\.\d+\S*/.exec(host.run(driver, ["--version"]).stdout)?.[0] ?? null);

  let permissions: SetupFacts["permissions"] = null;
  if (platform === "darwin" && driver !== null) {
    const ran = host.run(driver, ["permissions", "status", "--json"]);
    const granted = (name: string) => new RegExp(`"${name}"\\s*:\\s*(?:true|"granted"|\\{[^}]*"granted"\\s*:\\s*true)`).test(ran.stdout);
    if (ran.code === 0) {
      permissions = {
        accessibility: granted("accessibility") ? "granted" : "denied",
        screenRecording: granted("screen_recording") || granted("screenRecording") ? "granted" : "denied",
      };
    }
  }

  let runtime: SetupFacts["runtime"] = null;
  let runtimeReady = false;
  let runtimeError: string | null = null;
  for (const name of ["podman", "docker"] as const) {
    if (find(host, name) === null) continue;
    const info = host.run(name, ["info"]);
    if (info.code === 0) {
      runtime = name;
      runtimeReady = true;
      runtimeError = null;
      break;
    }
    if (runtime === null) {
      runtime = name;
      runtimeError = info.stderr.trim();
    }
  }

  return prerequisites({
    platform,
    packageManager: platform === "linux" ? (packageManagers.find((name) => find(host, name, ["/usr/bin", "/sbin"]) !== null) ?? null) : null,
    driverInstalled: driver !== null,
    driverVersion: version,
    displayServer: env.WAYLAND_DISPLAY ? "Wayland" : env.DISPLAY ? "X11" : null,
    permissions,
    runtime,
    runtimeReady,
    runtimeError,
    image: DESKTOP_IMAGE,
    imageReady: runtime !== null && runtimeReady && host.run(runtime, ["image", "inspect", DESKTOP_IMAGE]).code === 0,
  });
}

export function computerUseText(items: Prerequisite[]): string[] {
  const lines = ["computer use (optional):"];
  for (const item of items) {
    const target = item.target === "this-computer" ? "this computer" : "its own desktop";
    lines.push(`  ${item.state}: ${item.label} (${target}): ${item.detail}`);
    if (item.command !== null) lines.push(`    fix: ${item.command}`);
  }
  return lines;
}
