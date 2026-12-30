import { accessSync, constants as fsConstants, statSync } from "node:fs";
import { homedir } from "node:os";
import path from "node:path";
import { execCommand, spawnProcess, terminateProcess } from "@getpaseo/plugin/server";
import type { CuaConfig } from "../shared/contracts";

export interface CommandOutput {
  stdout: string;
  stderr: string;
  exitCode: number;
}

export type ExecRunner = (
  command: string,
  args: string[],
  options?: { timeout?: number; env?: NodeJS.ProcessEnv },
) => Promise<CommandOutput>;

export interface DriverDependencies {
  platform?: NodeJS.Platform;
  env?: NodeJS.ProcessEnv;
  homeDir?: string;
  tempDir?: string;
  isExecutable?: (filePath: string) => boolean;
  exec?: ExecRunner;
  spawn?: typeof spawnProcess;
  terminate?: typeof terminateProcess;
  now?: () => number;
}

export interface DiscoveredBinary {
  path: string;
  source:
    | "custom"
    | "env"
    | "path"
    | "local-bin"
    | "cua-home"
    | "app-bundle"
    | "windows-localappdata"
    | "npm";
}

export function defaultIsExecutable(filePath: string, platform = process.platform): boolean {
  try {
    const info = statSync(filePath);
    if (!info.isFile()) return false;
    if (platform === "win32") return true;
    accessSync(filePath, fsConstants.X_OK);
    return true;
  } catch {
    return false;
  }
}

export async function defaultExecRunner(
  command: string,
  args: string[],
  options?: { timeout?: number; env?: NodeJS.ProcessEnv },
): Promise<CommandOutput> {
  try {
    const { stdout, stderr } = await execCommand(command, args, {
      timeout: options?.timeout ?? 15_000,
      maxBuffer: 8 * 1024 * 1024,
      env: options?.env,
      shell: false,
    });
    return { stdout, stderr, exitCode: 0 };
  } catch (error) {
    const err = error as NodeJS.ErrnoException & {
      stdout?: string | Buffer;
      stderr?: string | Buffer;
      code?: number | string;
    };
    const stdout = typeof err.stdout === "string" ? err.stdout : err.stdout?.toString("utf8") ?? "";
    const stderr =
      typeof err.stderr === "string"
        ? err.stderr
        : err.stderr?.toString("utf8") ?? err.message ?? "";
    const exitCode = typeof err.code === "number" ? err.code : 1;
    return { stdout, stderr, exitCode };
  }
}

export function discoverCuaDriver(
  config: Pick<CuaConfig, "customBinaryPath">,
  deps: Pick<DriverDependencies, "platform" | "env" | "homeDir" | "isExecutable"> = {},
): DiscoveredBinary | null {
  const platform = deps.platform ?? process.platform;
  const env = deps.env ?? process.env;
  const home = deps.homeDir ?? homedir();
  const isExec = deps.isExecutable ?? ((p: string) => defaultIsExecutable(p, platform));
  const exe = platform === "win32" ? "cua-driver.exe" : "cua-driver";
  const pathSep = platform === "win32" ? ";" : ":";
  const joinPath = platform === "win32" ? path.win32.join : path.posix.join;

  const candidates: Array<DiscoveredBinary> = [];
  if (config.customBinaryPath?.trim()) {
    candidates.push({ path: config.customBinaryPath.trim(), source: "custom" });
  }
  if (env.CUA_DRIVER_PATH?.trim()) {
    candidates.push({ path: env.CUA_DRIVER_PATH.trim(), source: "env" });
  }
  const envPath = env.PATH ?? env.Path ?? "";
  for (const segment of envPath.split(pathSep)) {
    const dir = segment.trim();
    if (!dir) continue;
    candidates.push({ path: joinPath(dir, exe), source: "path" });
  }
  candidates.push(
    { path: joinPath(home, ".local", "bin", exe), source: "local-bin" },
    { path: joinPath(home, ".cua-driver", "packages", "current", exe), source: "cua-home" },
  );
  if (platform === "darwin") {
    candidates.push({
      path: "/Applications/CuaDriver.app/Contents/MacOS/cua-driver",
      source: "app-bundle",
    });
  }
  if (platform === "win32") {
    const localAppData =
      env.LOCALAPPDATA ?? joinPath(home, "AppData", "Local");
    candidates.push({
      path: joinPath(localAppData, "Programs", "CuaDriver", "cua-driver.exe"),
      source: "windows-localappdata",
    });
  }
  const npmBin = joinPath(process.cwd(), "node_modules", ".bin", exe);
  candidates.push({ path: npmBin, source: "npm" });

  const seen = new Set<string>();
  for (const candidate of candidates) {
    if (seen.has(candidate.path)) continue;
    seen.add(candidate.path);
    if (isExec(candidate.path)) return candidate;
  }
  return null;
}
