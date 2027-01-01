import { spawnSync } from "node:child_process";
import { closeSync, existsSync, fstatSync, lstatSync, openSync, readFileSync, readdirSync, realpathSync, readlinkSync, readSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { StringDecoder } from "node:string_decoder";
import { result } from "./cli.ts";
import { fail } from "./errors.ts";
import { linkedHome } from "./paseo-home.ts";
import { sha256File } from "./updates.ts";

const SKILL_ROOTS = [
  ".agents/skills", ".agent/skills", ".codex/skills", ".claude/skills", ".gemini/skills",
  ".gemini/config/skills", ".gemini/antigravity/skills", ".gemini/antigravity-cli/skills",
  ".config/opencode/skills", ".config/opencode/skill", ".opencode/skills", ".opencode/skill",
  ".cursor/skills", ".github/skills", ".windsurf/skills", ".kiro/skills", ".copilot/skills", ".microagent/skills",
];

export function outdatedSkills(release: string, home: string, codex?: string, config?: string): string[] {
  const candidates = SKILL_ROOTS.map((dir) => join(home, dir));
  if (codex) candidates.push(join(codex, "skills"));
  if (config) candidates.push(join(config, "opencode/skills"), join(config, "opencode/skill"));
  const roots = candidates.filter((dir) => existsSync(dir));
  if (!roots.length) return [];
  const issues: string[] = [];
  const seen = new Set<string>();
  function check(name: string, file: string, expected: string): void {
    for (const root of roots) {
      const dir = join(root, name);
      try {
        const instructions = join(dir, "SKILL.md");
        if (!existsSync(instructions) || !lstatSync(instructions).isFile()) continue;
        const key = realpathSync(dir);
        if (seen.has(key)) continue;
        const path = join(dir, file);
        if (existsSync(path)) {
          const stat = lstatSync(path);
          if (!stat.isFile() || stat.size > 8 * 1024 * 1024) continue;
          const actual = sha256File(path);
          if (!actual || actual === expected) continue;
        }
        seen.add(key);
        issues.push(`Outdated local skill: ${dir}. Open Settings > Skills to update.`);
      } catch {
        // Missing or inaccessible installations have no comparable version.
      }
    }
  }
  const bundle = join(release, "skills");
  if (existsSync(bundle)) {
    try {
      for (const name of readdirSync(bundle)) {
        if (name !== "paseo" && name !== "hexu" && !name.startsWith("paseo-")) continue;
        const source = join(bundle, name, "SKILL.md");
        if (!existsSync(source) || !lstatSync(source).isFile()) continue;
        const expected = sha256File(source);
        if (expected) check(name, "SKILL.md", expected);
      }
    } catch {
      // A release may disappear during cleanup.
    }
  }
  // hexu-ui embeds its files. A separately updated desktop may have different contents.
  const hashes = join(release, "hexu-ui-skills.sha256");
  if (existsSync(hashes)) {
    try {
      const tag = join(release, ".hexu-ui-tag");
      if (existsSync(tag) && readFileSync(tag, "utf8").trim() !== readFileSync(join(release, ".hexu-tag"), "utf8").trim()) return issues;
      for (const line of readFileSync(hashes, "utf8").split("\n")) {
        const match = /^([a-f0-9]{64})\s+\*?([a-z0-9-]+)\/(SKILL\.md|scripts\/[a-z0-9-]+\.ts)$/.exec(line.trim());
        if (match) check(match[2], match[3], match[1]);
      }
    } catch {
      // The desktop bundle is optional.
    }
  }
  return issues;
}

/** The folder that `--home`, `PASEO_HOME` or the link of hexu names, in this order. */
export function daemonHome(value = process.env.PASEO_HOME || undefined): string {
  if (value === undefined) return linkedHome();
  if (value === "~") return homedir();
  return resolve(value.startsWith("~/") ? join(homedir(), value.slice(2)) : value);
}

export interface WorkspaceSandboxConfigView {
  mode?: string;
  memory?: string;
  swap?: string;
  cpu?: string;
  tasks?: number;
}

export function daemonConfig(home: string) {
  const path = join(home, "config.json");
  let config: {
    daemon?: {
      listen?: string;
      git?: { useUgit?: boolean };
      workspaceSandbox?: WorkspaceSandboxConfigView;
    };
    log?: { file?: { path?: string } };
    worktrees?: { root?: string };
  } = {};
  let configError: string | null = null;
  try {
    const parsed = JSON.parse(readFileSync(path, "utf8").replace(/^\uFEFF/, ""));
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      configError = `${path}: expected a JSON object`;
    } else {
      config = parsed;
    }
  } catch (error) {
    const code = (error as { code?: string }).code;
    if (error instanceof SyntaxError) configError = `${path}: not valid JSON`;
    else if (code !== "ENOENT") configError = `cannot read daemon settings from ${path}`;
  }
  const listen = config.daemon?.listen;
  const endpoint = typeof listen === "string" ? listen.split(",")[0].trim() : "";
  if (listen !== undefined && !endpoint) configError = `${path}: daemon.listen needs a nonempty address`;
  const log = config.log?.file?.path;
  return {
    endpoint: endpoint || "127.0.0.1:6767",
    logPath: resolve(home, typeof log === "string" && log.length ? log : "daemon.log"),
    useUgit: config.daemon?.git?.useUgit,
    worktreesRoot: config.worktrees?.root,
    workspaceSandbox: config.daemon?.workspaceSandbox,
    configError,
  };
}

export function processExecutable(pid: number): string | null {
  if (process.platform === "darwin") {
    const path = spawnSync("ps", ["-p", String(pid), "-o", "comm="], { encoding: "utf8" }).stdout?.trim();
    return path?.startsWith("/") ? path : null;
  }
  if (process.platform !== "linux") return null;
  try {
    return readlinkSync(`/proc/${pid}/exe`).replace(/ \(deleted\)$/, "");
  } catch {
    return null;
  }
}

function daemonChildren(pid: number): number[] {
  try {
    const children = readFileSync(`/proc/${pid}/task/${pid}/children`, "utf8").trim();
    return children ? children.split(/\s+/).map(Number) : [];
  } catch {
    return [];
  }
}

function ownsSocket(pid: number, inode: string): boolean {
  try {
    return readdirSync(`/proc/${pid}/fd`).some((fd) => {
      try {
        return readlinkSync(`/proc/${pid}/fd/${fd}`) === `socket:[${inode}]`;
      } catch {
        return false;
      }
    });
  } catch {
    return false;
  }
}

export function listenOwnership(endpoint: string, pid: number | null, worker: number | null): string {
  const match = /:(\d+)$/.exec(endpoint);
  if (process.platform !== "linux" || !match || endpoint.startsWith("/") || endpoint.startsWith("unix:")) return "unknown";
  const port = Number(match[1]);
  if (!port || port > 65535) return "unknown";
  const inodes: string[] = [];
  try {
    for (const table of ["tcp", "tcp6"]) {
      for (const line of readFileSync(`/proc/net/${table}`, "utf8").split("\n").slice(1)) {
        const fields = line.trim().split(/\s+/);
        if (fields[3] === "0A" && parseInt(fields[1].split(":")[1], 16) === port) inodes.push(fields[9]);
      }
    }
  } catch {
    return "unknown";
  }
  if (!inodes.length) return "no_listener";
  if (pid === null) return "occupied";
  const owners = worker === null ? [pid, ...daemonChildren(pid)] : [pid, worker];
  if (inodes.every((inode) => owners.some((owner) => ownsSocket(owner, inode)))) return "daemon";
  return "unverified";
}

function emitLog(path: string, text: string): void {
  result({ path, text }, text, false);
}

export async function logs(path: string, lines: number, follow: boolean): Promise<void> {
  if (!existsLog(path)) fail("not_found", `no daemon log at ${path}`);
  let fd = openSync(path, "r");
  try {
    let stat = fstatSync(fd);
    let offset = stat.size;
    const blocks: Buffer[] = [];
    let breaks = 0;
    for (let end = offset; lines > 0 && end > 0 && breaks <= lines; ) {
      const start = Math.max(0, end - 65536);
      const block = Buffer.alloc(end - start);
      const count = readSync(fd, block, 0, block.length, start);
      blocks.unshift(block.subarray(0, count));
      for (let index = 0; index < count; index++) if (block[index] === 10) breaks++;
      end = start;
    }
    const text = Buffer.concat(blocks);
    let start = text.length;
    let remaining = lines;
    if (text[start - 1] === 10) start--;
    while (start > 0 && remaining > 0) if (text[--start] === 10) remaining--;
    const decoder = new StringDecoder("utf8");
    const snapshot = text.subarray(remaining === 0 && text[start] === 10 ? start + 1 : start);
    emitLog(path, follow ? decoder.write(snapshot) : decoder.end(snapshot));
    while (follow) {
      await new Promise((done) => setTimeout(done, 250));
      if (existsLog(path)) {
        const current = statSync(path);
        if (current.ino !== stat.ino || current.dev !== stat.dev || current.birthtimeMs !== stat.birthtimeMs) {
          const next = openSync(path, "r");
          closeSync(fd);
          fd = next;
          const pending = decoder.end();
          if (pending) emitLog(path, pending);
          offset = 0;
        }
      }
      stat = fstatSync(fd);
      if (stat.size < offset) {
        const pending = decoder.end();
        if (pending) emitLog(path, pending);
        offset = 0;
      }
      const size = Math.min(65536, stat.size - offset);
      if (size === 0) continue;
      const block = Buffer.alloc(size);
      const count = readSync(fd, block, 0, size, offset);
      offset += count;
      const chunk = decoder.write(block.subarray(0, count));
      if (chunk) emitLog(path, chunk);
    }
  } finally {
    closeSync(fd);
  }
}

function existsLog(path: string): boolean {
  try {
    return lstatSync(path).isFile() || statSync(path).isFile();
  } catch (error) {
    if ((error as { code?: string }).code === "ENOENT") return false;
    throw error;
  }
}
