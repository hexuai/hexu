import { createHash } from "node:crypto";
import { tmpdir } from "node:os";
import path from "node:path";
import type { McpStdioServerConfig } from "@getpaseo/protocol/agent-types";
import type { CuaConfig } from "../shared/contracts";
import type { CuaManifest } from "./driver-output";

export function managedSocketPath(
  dataDir: string,
  platform: NodeJS.Platform = process.platform,
  tempDir: string = tmpdir(),
): string {
  const hash = createHash("sha256").update(dataDir).digest("hex").slice(0, 12);
  if (platform === "win32") {
    return `\\\\.\\pipe\\paseo-cua-${hash}`;
  }
  const direct = path.join(dataDir, "cua-driver.sock");
  // Unix domain socket paths are capped around 104 bytes on macOS and 108 on Linux.
  if (Buffer.byteLength(direct) <= 96) {
    return direct;
  }
  return path.join(tempDir, `paseo-cua-${hash}.sock`);
}

export function effectiveSocketPath(
  config: Pick<CuaConfig, "customSocketPath">,
  dataDir: string,
  platform: NodeJS.Platform = process.platform,
  tempDir: string = tmpdir(),
): { socketPath: string; usingCustomSocket: boolean } {
  const custom = config.customSocketPath?.trim();
  if (custom) {
    return { socketPath: custom, usingCustomSocket: true };
  }
  return {
    socketPath: managedSocketPath(dataDir, platform, tempDir),
    usingCustomSocket: false,
  };
}

export function buildServeArgs(
  config: CuaConfig,
  socketPath: string,
  pidFile: string,
  manifest: CuaManifest | null,
): string[] {
  const args = [
    "serve",
    "--embedded",
    "--socket",
    socketPath,
    "--pid-file",
    pidFile,
    "--permission-mode",
    config.permissionMode,
  ];
  if (config.permissionMode === "unrestricted") {
    args.push("--dangerously-bypass-approvals");
  }
  const serveFlags = manifest?.subcommandFlags.serve;
  if (!config.cursorOverlay && (!serveFlags || serveFlags.has("--no-overlay") || serveFlags.size > 0)) {
    args.push("--no-overlay");
  }
  if (config.cursorOverlay) {
    if (config.cursorTheme) {
      args.push("--cursor-theme", config.cursorTheme);
    }
    if (config.cursorReducedMotion) {
      args.push("--cursor-reduced-motion", config.cursorReducedMotion);
    }
  }
  return args;
}

export function buildLocalMcpServer(
  config: CuaConfig,
  binaryPath: string,
  socketPath: string,
  manifest: CuaManifest | null,
): McpStdioServerConfig {
  const baseCommand = manifest?.mcpInvocation?.command || binaryPath;
  const baseArgs = manifest?.mcpInvocation?.args?.length
    ? [...manifest.mcpInvocation.args]
    : ["mcp"];
  const args = [...baseArgs];
  if (!args.includes("--embedded")) {
    args.push("--embedded");
  }
  if (!args.includes("--socket")) {
    args.push("--socket", socketPath);
  }
  if (config.cursorOverlay) {
    if (config.cursorTheme && !args.includes("--cursor-theme")) {
      args.push("--cursor-theme", config.cursorTheme);
    }
    if (config.cursorReducedMotion && !args.includes("--cursor-reduced-motion")) {
      args.push("--cursor-reduced-motion", config.cursorReducedMotion);
    }
  }
  return {
    type: "stdio",
    command: baseCommand,
    args,
  };
}
