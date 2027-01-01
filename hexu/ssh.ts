// ~/.ssh/config-powered SSH connection helper for hexu (`hexu ssh`).
// Kept self-contained and Porffor-compatible for both native compilation and `bun test hexu/`.
import { createHash } from "node:crypto";
import { spawn, spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readdirSync, readFileSync, statSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, isAbsolute, join, resolve } from "node:path";
import { fail } from "./errors.ts";
import { replaceFile } from "./files.ts";

export interface SshHostEntry {
  alias: string;
  hostname: string | null;
  user: string | null;
  port: number | null;
  identity_file: string | null;
  proxy_jump: string | null;
  source: string;
}

export interface SshListReport {
  config_path: string;
  exists: boolean;
  hosts: SshHostEntry[];
}

export interface RemoteDaemonProbe {
  installed: boolean;
  paseo_bin: string | null;
  hexu_bin: string | null;
  running: boolean;
  remote_port: number;
  hostname: string | null;
  server_id: string | null;
}

export interface SshConnectReport {
  host: string;
  config_alias: boolean;
  resolved_hostname: string | null;
  user: string | null;
  ssh_port: number | null;
  proxy_jump: string | null;
  remote_installed: boolean;
  remote_running: boolean;
  bootstrapped: boolean;
  tunnel_reused: boolean;
  local_port: number;
  remote_port: number;
  ws_url: string;
  server_id: string;
  hosts_file: string;
  opened_hexu_ui: boolean;
  changed: boolean;
}

export interface SshCommandOutput {
  status: number | null;
  stdout: string;
  stderr: string;
  errorCode?: string;
}

export interface LocalHealthResult {
  ok: boolean;
  serverId: string | null;
}

export interface SshContext {
  homeDir: string;
  paseoHome: string;
  sshConfigPath: string;
  interactive: boolean;
  hexuUiPath: string | null;
  runSsh: (args: string[], options?: { timeoutMs?: number }) => SshCommandOutput;
  checkLocalHealth: (port: number) => Promise<LocalHealthResult>;
  openHexuUi: (hexuUiPath: string, wsUrl: string) => boolean;
  onNote?: (message: string) => void;
}

export interface SshConnectOptions {
  host: string;
  bootstrap: boolean;
  localPort?: number;
  remotePort?: number;
  noOpen: boolean;
  sshConfigPath?: string;
}

const DEFAULT_REMOTE_PORT = 6767;
const DEFAULT_LOCAL_PORT_BASE = 16767;
const DEFAULT_LOCAL_PORT_SPAN = 1000;
const INSTALL_SCRIPT_URL = "https://raw.githubusercontent.com/maci0/hexu/main/install.sh";

export function defaultSshConfigPath(homeDir = homedir()): string {
  const envPath = process.env.HEXU_SSH_CONFIG;
  if (envPath && envPath.trim().length > 0) {
    return resolve(envPath.trim());
  }
  return join(homeDir, ".ssh", "config");
}

export function isWildcardHostPattern(pattern: string): boolean {
  if (pattern.length === 0) return true;
  return pattern.startsWith("!") || pattern.includes("*") || pattern.includes("?");
}

/** Matches an OpenSSH Host wildcard pattern (`*` and `?`) against an alias. */
function matchSshPattern(pattern: string, alias: string): boolean {
  let pIdx = 0;
  let sIdx = 0;
  let starIdx = -1;
  let matchIdx = 0;
  while (sIdx < alias.length) {
    if (pIdx < pattern.length && (pattern[pIdx] === "?" || pattern[pIdx] === alias[sIdx])) {
      pIdx += 1;
      sIdx += 1;
    } else if (pIdx < pattern.length && pattern[pIdx] === "*") {
      starIdx = pIdx;
      matchIdx = sIdx;
      pIdx += 1;
    } else if (starIdx !== -1) {
      pIdx = starIdx + 1;
      matchIdx += 1;
      sIdx = matchIdx;
    } else {
      return false;
    }
  }
  while (pIdx < pattern.length && pattern[pIdx] === "*") {
    pIdx += 1;
  }
  return pIdx === pattern.length;
}

function hostMatchesPatterns(patterns: string[], alias: string): boolean {
  let matched = false;
  for (const raw of patterns) {
    if (raw.startsWith("!")) {
      if (matchSshPattern(raw.slice(1), alias)) return false;
    } else if (matchSshPattern(raw, alias)) {
      matched = true;
    }
  }
  return matched;
}

/** Splits an ssh_config line into `[keyword, ...values]`, ignoring comments outside quotes. */
function parseSshConfigLine(line: string): { key: string; values: string[] } | null {
  const tokens: string[] = [];
  let current = "";
  let inQuotes = false;
  let quoteChar = "";
  let sawEquals = false;

  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i]!;
    if (inQuotes) {
      if (ch === quoteChar) {
        inQuotes = false;
      } else {
        current += ch;
      }
      continue;
    }
    if (ch === "#") {
      break;
    }
    if (ch === '"' || ch === "'") {
      inQuotes = true;
      quoteChar = ch;
      continue;
    }
    if (ch === "=" && tokens.length === 0 && !sawEquals) {
      sawEquals = true;
      if (current.length > 0) {
        tokens.push(current);
        current = "";
      }
      continue;
    }
    if (ch === " " || ch === "\t" || ch === "\r") {
      if (current.length > 0) {
        tokens.push(current);
        current = "";
      }
      continue;
    }
    current += ch;
  }
  if (current.length > 0) {
    tokens.push(current);
  }
  if (tokens.length < 2) {
    return null;
  }
  return { key: tokens[0]!.toLowerCase(), values: tokens.slice(1) };
}

function expandHome(rawPath: string, homeDir: string): string {
  if (rawPath === "~") return homeDir;
  if (rawPath.startsWith("~/")) return join(homeDir, rawPath.slice(2));
  return rawPath;
}

function expandIncludePattern(pattern: string, sshDir: string, homeDir: string): string[] {
  const expanded = expandHome(pattern, homeDir);
  const full = isAbsolute(expanded) ? expanded : join(sshDir, expanded);
  if (!full.includes("*") && !full.includes("?")) {
    return existsSync(full) ? [resolve(full)] : [];
  }
  const dir = dirname(full);
  const base = full.slice(dir.length + (dir.endsWith("/") || dir.endsWith("\\") ? 0 : 1));
  if (!existsSync(dir)) return [];
  try {
    const entries = readdirSync(dir).sort();
    const matched: string[] = [];
    for (const name of entries) {
      if (!matchSshPattern(base, name)) continue;
      const candidate = join(dir, name);
      try {
        if (statSync(candidate).isFile()) {
          matched.push(resolve(candidate));
        }
      } catch {
        // Skip unreadable entries.
      }
    }
    return matched;
  } catch {
    return [];
  }
}

interface ParsedStanza {
  patterns: string[];
  source: string;
  hostname: string | null;
  user: string | null;
  port: number | null;
  identity_file: string | null;
  proxy_jump: string | null;
}

function collectStanzas(
  filePath: string,
  sshDir: string,
  homeDir: string,
  visited: Set<string>,
  out: ParsedStanza[],
): void {
  const normalized = resolve(filePath);
  if (visited.has(normalized) || !existsSync(normalized)) {
    return;
  }
  visited.add(normalized);

  let content: string;
  try {
    content = readFileSync(normalized, "utf8");
  } catch {
    return;
  }

  let current: ParsedStanza | null = null;
  let inMatch = false;
  const lines = content.split("\n");
  for (const rawLine of lines) {
    const parsed = parseSshConfigLine(rawLine);
    if (!parsed) continue;
    const { key, values } = parsed;

    if (key === "include") {
      for (const pattern of values) {
        const included = expandIncludePattern(pattern, sshDir, homeDir);
        for (const incPath of included) {
          collectStanzas(incPath, sshDir, homeDir, visited, out);
        }
      }
      continue;
    }

    if (key === "match") {
      inMatch = true;
      current = null;
      continue;
    }

    if (key === "host") {
      inMatch = false;
      current = {
        patterns: values,
        source: normalized,
        hostname: null,
        user: null,
        port: null,
        identity_file: null,
        proxy_jump: null,
      };
      out.push(current);
      continue;
    }

    if (inMatch || current === null) {
      continue;
    }

    const value = values.join(" ").trim();
    if (!value) continue;

    if (key === "hostname" && current.hostname === null) {
      current.hostname = value;
    } else if (key === "user" && current.user === null) {
      current.user = value;
    } else if (key === "port" && current.port === null) {
      const parsedPort = Number(value);
      if (Number.isInteger(parsedPort) && parsedPort >= 1 && parsedPort <= 65535) {
        current.port = parsedPort;
      }
    } else if (key === "identityfile" && current.identity_file === null) {
      current.identity_file = value;
    } else if (key === "proxyjump" && current.proxy_jump === null) {
      current.proxy_jump = value;
    }
  }
}

/** Parses `~/.ssh/config` (including `Include` files), returning concrete Host aliases with OpenSSH first-match-wins values. */
export function parseSshConfig(
  configPath?: string,
  homeDir = homedir(),
): SshListReport {
  const resolvedPath = resolve(configPath ?? defaultSshConfigPath(homeDir));
  if (!existsSync(resolvedPath)) {
    return { config_path: resolvedPath, exists: false, hosts: [] };
  }
  const sshDir = join(homeDir, ".ssh");
  const stanzas: ParsedStanza[] = [];
  collectStanzas(resolvedPath, sshDir, homeDir, new Set<string>(), stanzas);

  const aliasOrder: string[] = [];
  const aliasSource = new Map<string, string>();
  for (const stanza of stanzas) {
    for (const pattern of stanza.patterns) {
      if (isWildcardHostPattern(pattern)) continue;
      if (!aliasSource.has(pattern)) {
        aliasSource.set(pattern, stanza.source);
        aliasOrder.push(pattern);
      }
    }
  }

  const hosts: SshHostEntry[] = [];
  for (const alias of aliasOrder) {
    const entry: SshHostEntry = {
      alias,
      hostname: null,
      user: null,
      port: null,
      identity_file: null,
      proxy_jump: null,
      source: aliasSource.get(alias) ?? resolvedPath,
    };
    for (const stanza of stanzas) {
      if (!hostMatchesPatterns(stanza.patterns, alias)) continue;
      if (entry.hostname === null && stanza.hostname !== null) entry.hostname = stanza.hostname;
      if (entry.user === null && stanza.user !== null) entry.user = stanza.user;
      if (entry.port === null && stanza.port !== null) entry.port = stanza.port;
      if (entry.identity_file === null && stanza.identity_file !== null) entry.identity_file = stanza.identity_file;
      if (entry.proxy_jump === null && stanza.proxy_jump !== null) entry.proxy_jump = stanza.proxy_jump;
    }
    hosts.push(entry);
  }

  return { config_path: resolvedPath, exists: true, hosts };
}

export function formatSshListText(report: SshListReport): string {
  if (!report.exists) {
    return `No SSH config found at ${report.config_path}`;
  }
  if (report.hosts.length === 0) {
    return `No non-wildcard Host aliases found in ${report.config_path}`;
  }
  const rows: string[][] = [];
  for (const host of report.hosts) {
    const target = host.hostname ?? host.alias;
    const withUser = host.user ? `${host.user}@${target}` : target;
    const withPort = host.port ? `${withUser}:${host.port}` : withUser;
    const extras: string[] = [];
    if (host.proxy_jump) extras.push(`via ${host.proxy_jump}`);
    if (host.identity_file) extras.push(`key ${host.identity_file}`);
    rows.push([host.alias, withPort, extras.join(", ")]);
  }
  const aliasW = Math.max(...rows.map((r) => r[0]!.length));
  const targetW = Math.max(...rows.map((r) => r[1]!.length));
  return rows
    .map(([alias, target, extra]) =>
      extra ? `${alias!.padEnd(aliasW)}  ${target!.padEnd(targetW)}  ${extra}` : `${alias!.padEnd(aliasW)}  ${target}`,
    )
    .join("\n");
}

export function validateSshHost(host: string): string {
  const trimmed = host.trim();
  if (trimmed.length === 0) {
    fail("usage", "missing <host>", "usage: hexu ssh <host> or hexu ssh --list");
  }
  if (trimmed.startsWith("-")) {
    fail("usage", `invalid SSH host "${trimmed}": must not start with "-"`);
  }
  for (let i = 0; i < trimmed.length; i += 1) {
    const code = trimmed.charCodeAt(i);
    if (code <= 0x20 || code === 0x7f) {
      fail("usage", `invalid SSH host "${trimmed}": contains whitespace or control characters`);
    }
  }
  return trimmed;
}

export function validatePort(value: number, flagName: string): number {
  if (!Number.isInteger(value) || value < 1 || value > 65535) {
    fail("usage", `${flagName} must be an integer between 1 and 65535`);
  }
  return value;
}

/** Deterministic local tunnel port in 16767..17766 so repeated `hexu ssh <host>` reuses the same endpoint. */
export function defaultLocalPortForHost(host: string): number {
  const digest = createHash("sha256").update(host).digest();
  const num = ((digest[0] ?? 0) << 8) | (digest[1] ?? 0);
  return DEFAULT_LOCAL_PORT_BASE + (num % DEFAULT_LOCAL_PORT_SPAN);
}

const REMOTE_PROBE_SCRIPT = [
  'PATH="$HOME/.local/bin:/usr/local/bin:$PATH"',
  'PASEO_BIN=$(command -v hexud 2>/dev/null || command -v paseo 2>/dev/null || true)',
  'HEXU_BIN=$(command -v hexu 2>/dev/null || true)',
  'PORT=6767',
  'if [ -f "$HOME/.paseo/config.json" ]; then',
  '  CFG_PORT=$(sed -n \'s/.*"listen"[[:space:]]*:[[:space:]]*"[^"]*:\\([0-9][0-9]*\\)".*/\\1/p\' "$HOME/.paseo/config.json" | head -n 1)',
  '  [ -n "$CFG_PORT" ] && PORT="$CFG_PORT"',
  'fi',
  'HEALTH=""',
  'if command -v curl >/dev/null 2>&1; then',
  '  HEALTH=$(curl -fsS --max-time 2 "http://127.0.0.1:${PORT}/api/health" 2>/dev/null || true)',
  'elif command -v wget >/dev/null 2>&1; then',
  '  HEALTH=$(wget -qO- -T 2 "http://127.0.0.1:${PORT}/api/health" 2>/dev/null || true)',
  'fi',
  'RUNNING=0',
  '[ -n "$HEALTH" ] && RUNNING=1',
  'if [ "$RUNNING" = "0" ] && [ -n "$PASEO_BIN" ]; then',
  '  if "$PASEO_BIN" daemon status --json 2>/dev/null | grep -q \'"running"[[:space:]]*:[[:space:]]*true\'; then',
  '    RUNNING=1',
  '  fi',
  'fi',
  'HOST_NAME=$(hostname 2>/dev/null || true)',
  'printf "PASEO_BIN=%s\\nTP_BIN=%s\\nPORT=%s\\nRUNNING=%s\\nHOSTNAME=%s\\nHEALTH=%s\\n" "$PASEO_BIN" "$HEXU_BIN" "$PORT" "$RUNNING" "$HOST_NAME" "$HEALTH"',
].join("\n");

const REMOTE_BOOTSTRAP_INSTALL_SCRIPT = [
  "set -e",
  'PATH="$HOME/.local/bin:/usr/local/bin:$PATH"',
  'if command -v curl >/dev/null 2>&1; then',
  `  curl -fsSL ${INSTALL_SCRIPT_URL} | sh`,
  'elif command -v wget >/dev/null 2>&1; then',
  `  wget -qO- ${INSTALL_SCRIPT_URL} | sh`,
  "else",
  '  echo "curl or wget is required to bootstrap hexu on the remote host" >&2',
  "  exit 1",
  "fi",
].join("\n");

const REMOTE_BOOTSTRAP_START_SCRIPT = [
  "set -e",
  'PATH="$HOME/.local/bin:/usr/local/bin:$PATH"',
  'if command -v hexu >/dev/null 2>&1; then',
  "  hexu start",
  'elif command -v hexud >/dev/null 2>&1; then',
  "  hexud daemon start",
  'elif command -v paseo >/dev/null 2>&1; then',
  "  paseo daemon start",
  "else",
  '  echo "hexud was not found after install" >&2',
  "  exit 1",
  "fi",
].join("\n");

export function parseRemoteProbeOutput(stdout: string): RemoteDaemonProbe {
  const fields: Record<string, string> = {};
  for (const rawLine of stdout.split("\n")) {
    const line = rawLine.trimEnd();
    const eq = line.indexOf("=");
    if (eq <= 0) continue;
    const key = line.slice(0, eq);
    const value = line.slice(eq + 1);
    fields[key] = value;
  }

  const paseoBin = fields.PASEO_BIN && fields.PASEO_BIN.length > 0 ? fields.PASEO_BIN : null;
  const hexuBin = fields.HEXU_BIN && fields.HEXU_BIN.length > 0 ? fields.HEXU_BIN : null;
  const parsedPort = Number(fields.PORT ?? "");
  const remotePort =
    Number.isInteger(parsedPort) && parsedPort >= 1 && parsedPort <= 65535
      ? parsedPort
      : DEFAULT_REMOTE_PORT;
  let serverId: string | null = null;
  let hostname = fields.HOSTNAME && fields.HOSTNAME.length > 0 ? fields.HOSTNAME : null;

  if (fields.HEALTH && fields.HEALTH.trim().startsWith("{")) {
    try {
      const health = JSON.parse(fields.HEALTH) as Record<string, unknown>;
      if (typeof health.serverId === "string" && health.serverId.length > 0) {
        serverId = health.serverId;
      }
      if (typeof health.hostname === "string" && health.hostname.length > 0) {
        hostname = health.hostname;
      }
    } catch {
      // Ignore malformed remote health JSON.
    }
  }

  const running = fields.RUNNING === "1";
  const installed = paseoBin !== null || running;

  return {
    installed,
    paseo_bin: paseoBin,
    hexu_bin: hexuBin,
    running,
    remote_port: remotePort,
    hostname,
    server_id: serverId,
  };
}

function buildBaseSshArgs(options: { sshConfigPath?: string; interactive: boolean }): string[] {
  const args: string[] = [
    "-o",
    "ConnectTimeout=15",
    "-o",
    "ServerAliveInterval=15",
    "-o",
    "ServerAliveCountMax=3",
  ];
  if (!options.interactive) {
    args.push("-o", "BatchMode=yes");
  }
  if (options.sshConfigPath) {
    args.push("-F", options.sshConfigPath);
  }
  return args;
}

function assertSshSucceeded(result: SshCommandOutput, host: string, action: string): void {
  if (result.errorCode === "ENOENT") {
    fail("not_found", "ssh executable not found on PATH", "install an OpenSSH client and try again");
  }
  if (result.status !== 0) {
    const detail = result.stderr.trim() || result.stdout.trim() || `exit code ${result.status ?? "unknown"}`;
    fail("unavailable", `ssh ${action} on ${host} failed: ${detail}`);
  }
}

export interface UpsertHostEntryInput {
  paseoHome: string;
  serverId: string;
  label: string;
  localPort: number;
  sshHost: string;
}

/** Upserts an SSH-forwarded host entry in `<PASEO_HOME>/hosts.json` so hexu-ui discovers it directly. */
export function upsertSshHostRegistration(input: UpsertHostEntryInput): { hostsFile: string; changed: boolean } {
  const hostsFile = join(input.paseoHome, "hosts.json");
  const targetDescription = `127.0.0.1:${input.localPort}`;
  let existing: Record<string, unknown>[] = [];
  if (existsSync(hostsFile)) {
    try {
      const parsed = JSON.parse(readFileSync(hostsFile, "utf8"));
      if (Array.isArray(parsed)) {
        existing = parsed.filter(
          (item): item is Record<string, unknown> =>
            typeof item === "object" && item !== null && !Array.isArray(item),
        );
      }
    } catch {
      existing = [];
    }
  }

  const nextEntry: Record<string, unknown> = {
    serverId: input.serverId,
    label: input.label,
    status: "connected",
    targetDescription,
    sshHost: input.sshHost,
  };

  let matchedIndex = -1;
  for (let i = 0; i < existing.length; i += 1) {
    const row = existing[i]!;
    if (
      row.serverId === input.serverId ||
      row.sshHost === input.sshHost ||
      row.targetDescription === targetDescription
    ) {
      matchedIndex = i;
      break;
    }
  }

  let changed = true;
  if (matchedIndex >= 0) {
    const prev = existing[matchedIndex]!;
    changed =
      prev.serverId !== nextEntry.serverId ||
      prev.label !== nextEntry.label ||
      prev.status !== nextEntry.status ||
      prev.targetDescription !== nextEntry.targetDescription ||
      prev.sshHost !== nextEntry.sshHost;
    existing[matchedIndex] = { ...prev, ...nextEntry };
  } else {
    existing.push(nextEntry);
  }

  if (changed || !existsSync(hostsFile)) {
    mkdirSync(input.paseoHome, { recursive: true });
    replaceFile(hostsFile, `${JSON.stringify(existing, null, 2)}\n`);
    if (process.platform !== "win32") {
      try {
        chmodSync(hostsFile, 0o600);
      } catch {
        // Best-effort private permissions.
      }
    }
  }

  return { hostsFile, changed };
}

export async function defaultCheckLocalHealth(port: number): Promise<LocalHealthResult> {
  try {
    const response = await fetch(`http://127.0.0.1:${port}/api/health`, {
      signal: AbortSignal.timeout(1500),
    });
    if (!response.ok) {
      return { ok: false, serverId: null };
    }
    try {
      const body = (await response.json()) as Record<string, unknown>;
      const serverId =
        typeof body.serverId === "string" && body.serverId.length > 0 ? body.serverId : null;
      return { ok: true, serverId };
    } catch {
      return { ok: true, serverId: null };
    }
  } catch {
    return { ok: false, serverId: null };
  }
}

export function defaultRunSsh(args: string[], options?: { timeoutMs?: number }): SshCommandOutput {
  const res = spawnSync("ssh", args, {
    encoding: "utf8",
    timeout: options?.timeoutMs ?? 30_000,
  });
  return {
    status: res.status,
    stdout: res.stdout ?? "",
    stderr: res.stderr ?? "",
    errorCode: (res.error as NodeJS.ErrnoException | undefined)?.code,
  };
}

export function defaultOpenHexuUi(hexuUiPath: string, wsUrl: string): boolean {
  try {
    const child = spawn(hexuUiPath, ["--url", wsUrl], {
      detached: true,
      stdio: "ignore",
    });
    child.unref();
    return true;
  } catch {
    return false;
  }
}

export function defaultSshContext(options: {
  paseoHome: string;
  sshConfigPath?: string;
  interactive: boolean;
  hexuUiPath: string | null;
  onNote?: (message: string) => void;
}): SshContext {
  const homeDir = homedir();
  return {
    homeDir,
    paseoHome: options.paseoHome,
    sshConfigPath: options.sshConfigPath ?? defaultSshConfigPath(homeDir),
    interactive: options.interactive,
    hexuUiPath: options.hexuUiPath,
    runSsh: defaultRunSsh,
    checkLocalHealth: defaultCheckLocalHealth,
    openHexuUi: defaultOpenHexuUi,
    onNote: options.onNote,
  };
}

export async function runSshConnect(
  ctx: SshContext,
  options: SshConnectOptions,
): Promise<SshConnectReport> {
  const host = validateSshHost(options.host);
  const configPath = options.sshConfigPath ?? ctx.sshConfigPath;
  const configList = parseSshConfig(configPath, ctx.homeDir);
  const aliasEntry = configList.hosts.find((entry) => entry.alias === host) ?? null;

  const localPort =
    options.localPort !== undefined
      ? validatePort(options.localPort, "--port")
      : defaultLocalPortForHost(host);
  const explicitRemotePort =
    options.remotePort !== undefined ? validatePort(options.remotePort, "--remote-port") : undefined;

  const sshOpts = buildBaseSshArgs({
    sshConfigPath: options.sshConfigPath,
    interactive: ctx.interactive,
  });

  ctx.onNote?.(`checking hexud on ${host}...`);
  const probeRun = ctx.runSsh([...sshOpts, "--", host, REMOTE_PROBE_SCRIPT]);
  assertSshSucceeded(probeRun, host, "probe");
  let probe = parseRemoteProbeOutput(probeRun.stdout);
  let bootstrapped = false;

  if (!probe.installed) {
    if (!options.bootstrap) {
      fail(
        "not_found",
        `hexud is not installed on ${host}`,
        `install and start it via SSH with: hexu ssh ${host} --bootstrap`,
      );
    }
    ctx.onNote?.(`installing hexu on ${host}...`);
    const installRun = ctx.runSsh([...sshOpts, "--", host, REMOTE_BOOTSTRAP_INSTALL_SCRIPT], {
      timeoutMs: 180_000,
    });
    assertSshSucceeded(installRun, host, "bootstrap install");
    bootstrapped = true;
  }

  if (!probe.running || bootstrapped) {
    if (!probe.running && !options.bootstrap) {
      fail(
        "daemon",
        `hexud is installed on ${host} (${probe.paseo_bin ?? "hexud"}) but not running`,
        `start it remotely with: hexu ssh ${host} --bootstrap`,
      );
    }
    if (!probe.running) {
      ctx.onNote?.(`starting hexud daemon on ${host}...`);
      const startRun = ctx.runSsh([...sshOpts, "--", host, REMOTE_BOOTSTRAP_START_SCRIPT], {
        timeoutMs: 60_000,
      });
      assertSshSucceeded(startRun, host, "bootstrap start");
      bootstrapped = true;
    }
    if (bootstrapped) {
      const reProbe = ctx.runSsh([...sshOpts, "--", host, REMOTE_PROBE_SCRIPT]);
      assertSshSucceeded(reProbe, host, "re-probe");
      probe = parseRemoteProbeOutput(reProbe.stdout);
      if (!probe.running) {
        fail("daemon", `hexud failed to start on ${host}`, "check remote daemon logs with: ssh " + host + " hexu logs");
      }
    }
  }

  const remotePort = explicitRemotePort ?? probe.remote_port;
  const serverId = probe.server_id ?? `ssh:${host}`;

  // Reuse an already-active local tunnel to the same remote daemon when healthy.
  const existingHealth = await ctx.checkLocalHealth(localPort);
  let tunnelReused = false;
  if (
    existingHealth.ok &&
    (probe.server_id === null ||
      existingHealth.serverId === null ||
      existingHealth.serverId === probe.server_id)
  ) {
    tunnelReused = true;
  } else {
    ctx.onNote?.(`forwarding 127.0.0.1:${localPort} -> ${host}:127.0.0.1:${remotePort}...`);
    const forwardArgs = [
      ...sshOpts,
      "-f",
      "-N",
      "-o",
      "ExitOnForwardFailure=yes",
      "-L",
      `127.0.0.1:${localPort}:127.0.0.1:${remotePort}`,
      "--",
      host,
    ];
    const forwardRun = ctx.runSsh(forwardArgs, { timeoutMs: 30_000 });
    assertSshSucceeded(forwardRun, host, "port forward");
  }

  const wsUrl = `ws://127.0.0.1:${localPort}/ws`;
  const registration = upsertSshHostRegistration({
    paseoHome: ctx.paseoHome,
    serverId,
    label: `${host} (SSH)`,
    localPort,
    sshHost: host,
  });

  let openedHexuUi = false;
  if (!options.noOpen && ctx.interactive && ctx.hexuUiPath) {
    openedHexuUi = ctx.openHexuUi(ctx.hexuUiPath, wsUrl);
  }

  return {
    host,
    config_alias: aliasEntry !== null,
    resolved_hostname: aliasEntry?.hostname ?? probe.hostname,
    user: aliasEntry?.user ?? null,
    ssh_port: aliasEntry?.port ?? null,
    proxy_jump: aliasEntry?.proxy_jump ?? null,
    remote_installed: probe.installed,
    remote_running: probe.running,
    bootstrapped,
    tunnel_reused: tunnelReused,
    local_port: localPort,
    remote_port: remotePort,
    ws_url: wsUrl,
    server_id: serverId,
    hosts_file: registration.hostsFile,
    opened_hexu_ui: openedHexuUi,
    changed: bootstrapped || !tunnelReused || registration.changed,
  };
}

export function formatSshConnectText(report: SshConnectReport): string {
  const lines = [
    `host: ${report.host}${report.resolved_hostname && report.resolved_hostname !== report.host ? ` (${report.resolved_hostname})` : ""}`,
    `tunnel: 127.0.0.1:${report.local_port} -> remote 127.0.0.1:${report.remote_port} (${report.tunnel_reused ? "reused" : "active"})`,
    `endpoint: ${report.ws_url}`,
    `registered: ${report.hosts_file}`,
  ];
  if (report.bootstrapped) {
    lines.push("bootstrap: installed/started hexud on remote host");
  }
  if (report.opened_hexu_ui) {
    lines.push("hexu-ui: opened");
  } else {
    lines.push(`connect: hexu-ui --url ${report.ws_url}`);
  }
  return lines.join("\n");
}
