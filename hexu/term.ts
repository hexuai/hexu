// Scriptable Paseo terminal management (`hexu term`) inspired by Rex and Eternal Terminal.
// Porffor-compatible TypeScript with zero external dependencies.
import { randomBytes } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { note, outputFormat, result } from "./cli.ts";
import { fail } from "./errors.ts";
import { PaseoWsSession } from "./ws-client.ts";

const STORE_VERSION = 1;
const STORE_FILENAME = "hexu-term-state.json";
const EXITS_DIRNAME = "hexu-term-exits";
const MAX_STORED_ENTRIES = 200;
const DETACH_BYTE = 0x1d; // Ctrl-]
const ATTACH_RECONNECT_MAX_MS = 15_000;

export const TERMINAL_STREAM_OPCODE = {
  Output: 0x01,
  Input: 0x02,
  Resize: 0x03,
  Snapshot: 0x04,
  Restore: 0x05,
  ReplayBegin: 0x06,
  ReplayData: 0x07,
  ReplayEnd: 0x08,
} as const;

export interface DaemonTerminalInfo {
  id: string;
  name: string;
  cwd: string;
  workspaceId?: string;
  title?: string;
  createdAt?: string | null;
  isScript?: boolean;
  activity?: {
    state?: string;
    attentionReason?: string | null;
    changedAt?: number;
  } | null;
  // Optional forward-compatible daemon fields.
  status?: string;
  exitCode?: number | null;
  attached?: boolean;
  orphaned?: boolean;
  subscriberCount?: number;
  attachedClients?: number;
}

export interface TermMetaEntry {
  id: string;
  label: string | null;
  workspaceId: string | null;
  cwd: string;
  command: string | null;
  exitFile: string | null;
  status: string;
  exitCode: number | null;
  createdAt: string;
  finishedAt: string | null;
  attachedPid: number | null;
  attachedAt: string | null;
  detachedAt: string | null;
  createdByHexu: boolean;
}

export interface TermMetaStore {
  version: number;
  terminals: Record<string, TermMetaEntry>;
}

export interface TermListRow {
  id: string;
  label: string | null;
  name: string;
  title: string | null;
  workspace_id: string | null;
  cwd: string;
  status: string;
  exit_code: number | null;
  command: string | null;
  attached: boolean;
  orphaned: boolean;
  created_at: string | null;
}

export interface OrphanCandidate {
  id: string;
  label: string | null;
  workspace_id: string | null;
  cwd: string;
  reason: "daemon_orphaned" | "dead_client" | "detached" | "missing_workspace";
}

export interface TermBaseOptions {
  home: string;
  host?: string;
}

function isProcessAlive(pid: number | null | undefined): boolean {
  if (typeof pid !== "number" || !Number.isSafeInteger(pid) || pid <= 0) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (err) {
    return (err as { code?: string })?.code === "EPERM";
  }
}

export function termStorePath(home: string): string {
  return join(home, STORE_FILENAME);
}

export function termExitsDir(home: string): string {
  return join(home, EXITS_DIRNAME);
}

function writePrivateFileAtomic(filePath: string, content: string): void {
  const dir = dirname(filePath);
  mkdirSync(dir, { recursive: true });
  const tmp = `${filePath}.${process.pid}.${randomBytes(4).toString("hex")}.tmp`;
  try {
    writeFileSync(tmp, content, { encoding: "utf8", mode: 0o600 });
    if (process.platform !== "win32") {
      try {
        chmodSync(tmp, 0o600);
      } catch {
        // Best-effort permission hardening on POSIX.
      }
    }
    renameSync(tmp, filePath);
  } catch (err) {
    rmSync(tmp, { force: true });
    throw err;
  }
}

export function loadTermMetaStore(home: string): TermMetaStore {
  const path = termStorePath(home);
  if (!existsSync(path)) return { version: STORE_VERSION, terminals: {} };
  try {
    const parsed = JSON.parse(readFileSync(path, "utf8")) as Record<string, unknown>;
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return { version: STORE_VERSION, terminals: {} };
    }
    const version = typeof parsed.version === "number" ? parsed.version : STORE_VERSION;
    if (version > STORE_VERSION) {
      // Preserve newer schema versions untouched.
      return { version, terminals: (parsed.terminals as Record<string, TermMetaEntry>) ?? {} };
    }
    const rawTerminals = parsed.terminals;
    if (!rawTerminals || typeof rawTerminals !== "object" || Array.isArray(rawTerminals)) {
      return { version: STORE_VERSION, terminals: {} };
    }
    return { version: STORE_VERSION, terminals: rawTerminals as Record<string, TermMetaEntry> };
  } catch {
    return { version: STORE_VERSION, terminals: {} };
  }
}

export function saveTermMetaStore(home: string, store: TermMetaStore): void {
  if (store.version > STORE_VERSION) return;
  const entries = Object.values(store.terminals);
  if (entries.length > MAX_STORED_ENTRIES) {
    entries.sort((a, b) => {
      const aRunning = a.status === "running" ? 1 : 0;
      const bRunning = b.status === "running" ? 1 : 0;
      if (aRunning !== bRunning) return bRunning - aRunning;
      return b.createdAt.localeCompare(a.createdAt);
    });
    const kept: Record<string, TermMetaEntry> = {};
    for (let i = 0; i < MAX_STORED_ENTRIES; i++) {
      const entry = entries[i];
      if (entry) kept[entry.id] = entry;
    }
    for (let i = MAX_STORED_ENTRIES; i < entries.length; i++) {
      const dropped = entries[i];
      if (dropped?.exitFile) rmSync(dropped.exitFile, { force: true });
    }
    store = { version: STORE_VERSION, terminals: kept };
  }
  writePrivateFileAtomic(termStorePath(home), JSON.stringify(store, null, 2) + "\n");
}

function updateTermMeta(home: string, id: string, updater: (prev: TermMetaEntry | undefined) => TermMetaEntry | null): void {
  try {
    const store = loadTermMetaStore(home);
    if (store.version > STORE_VERSION) return;
    const next = updater(store.terminals[id]);
    if (next === null) {
      delete store.terminals[id];
    } else {
      store.terminals[id] = next;
    }
    saveTermMetaStore(home, store);
  } catch {
    // Metadata persistence must never break terminal commands on read-only homes.
  }
}

export function readExitCodeFile(exitFile: string | null | undefined): number | null {
  if (!exitFile || !existsSync(exitFile)) return null;
  try {
    const raw = readFileSync(exitFile, "utf8").trim();
    if (!/^-?\d+$/.test(raw)) return null;
    const code = Number(raw);
    return Number.isSafeInteger(code) ? code : null;
  } catch {
    return null;
  }
}

/** Builds a POSIX or Windows command wrapper that atomically records the command's exit code. */
export function buildWrappedCommand(
  cmd: string[],
  exitFile: string | null,
  platform: NodeJS.Platform = process.platform,
): { command?: string; args?: string[] } {
  if (cmd.length === 0) return {};
  if (!exitFile) {
    return { command: cmd[0], args: cmd.slice(1) };
  }

  if (platform === "win32") {
    const quoteArg = (arg: string) =>
      /[\s"&|<>^()]/.test(arg) ? `"${arg.replace(/"/g, '""')}"` : arg;
    const line = cmd.length === 1 ? cmd[0] : cmd.map(quoteArg).join(" ");
    const script = `(${line}) & set "__hexu_rc=!ERRORLEVEL!" & (echo !__hexu_rc!>"${exitFile}") & exit /b !__hexu_rc!`;
    return { command: "cmd.exe", args: ["/v:on", "/d", "/s", "/c", script] };
  }

  const singleShellExpr =
    cmd.length === 1 &&
    /[\s;&|<>()$`"'\\*?[\]{}~]/.test(cmd[0]) &&
    !existsSync(cmd[0]);

  if (singleShellExpr) {
    const wrapper =
      '__hexu_ef="$1"; __hexu_cmd="$2"; /bin/sh -c "$__hexu_cmd"; __hexu_rc=$?; ' +
      'printf "%d\\n" "$__hexu_rc" > "$__hexu_ef.tmp" && mv -f "$__hexu_ef.tmp" "$__hexu_ef"; exit "$__hexu_rc"';
    return { command: "/bin/sh", args: ["-c", wrapper, "hexu-term", exitFile, cmd[0]] };
  }

  const wrapper =
    '__hexu_ef="$1"; shift; "$@"; __hexu_rc=$?; ' +
    'printf "%d\\n" "$__hexu_rc" > "$__hexu_ef.tmp" && mv -f "$__hexu_ef.tmp" "$__hexu_ef"; exit "$__hexu_rc"';
  return { command: "/bin/sh", args: ["-c", wrapper, "hexu-term", exitFile, ...cmd] };
}

/** Expands CLI key tokens (Enter, Tab, C-c, etc.) unless literal mode is requested. */
export function expandKeyTokens(tokens: string[], literal = false): string {
  if (literal) return tokens.join(" ");
  let out = "";
  for (let i = 0; i < tokens.length; i++) {
    const token = tokens[i];
    const mapped = mapKeyToken(token);
    if (mapped !== null) {
      out += mapped;
    } else {
      if (i > 0 && mapKeyToken(tokens[i - 1]) === null) out += " ";
      out += token;
    }
  }
  return out;
}

function mapKeyToken(token: string): string | null {
  switch (token) {
    case "Enter":
      return "\r";
    case "Tab":
      return "\t";
    case "Escape":
    case "Esc":
      return "\u001b";
    case "Space":
      return " ";
    case "BSpace":
      return "\u007f";
    case "Up":
      return "\u001b[A";
    case "Down":
      return "\u001b[B";
    case "Right":
      return "\u001b[C";
    case "Left":
      return "\u001b[D";
    case "C-c":
      return "\u0003";
    case "C-d":
      return "\u0004";
    case "C-z":
      return "\u001a";
    case "C-l":
      return "\u000c";
    case "C-a":
      return "\u0001";
    case "C-e":
      return "\u0005";
    case "C-u":
      return "\u0015";
    case "C-k":
      return "\u000b";
    default:
      return null;
  }
}

export function encodeTerminalBinaryFrame(opcode: number, slot: number, payload?: Uint8Array | string): Uint8Array {
  const bytes =
    payload === undefined
      ? new Uint8Array(0)
      : typeof payload === "string"
        ? Buffer.from(payload, "utf8")
        : payload;
  const out = new Uint8Array(2 + bytes.byteLength);
  out[0] = opcode & 0xff;
  out[1] = slot & 0xff;
  if (bytes.byteLength > 0) out.set(bytes, 2);
  return out;
}

export function decodeTerminalBinaryFrame(
  bytes: Uint8Array,
): { opcode: number; slot: number; payload: Uint8Array } | null {
  if (bytes.byteLength < 2) return null;
  const opcode = bytes[0];
  if (opcode < TERMINAL_STREAM_OPCODE.Output || opcode > TERMINAL_STREAM_OPCODE.ReplayEnd) return null;
  return { opcode, slot: bytes[1], payload: bytes.subarray(2) };
}

/** Splits an input chunk at the first Ctrl-] (0x1d) detach byte. */
export function splitDetachByte(chunk: Uint8Array, detachByte = DETACH_BYTE): { before: Uint8Array; detached: boolean } {
  for (let i = 0; i < chunk.byteLength; i++) {
    if (chunk[i] === detachByte) {
      return { before: chunk.subarray(0, i), detached: true };
    }
  }
  return { before: chunk, detached: false };
}

/** Renders a JSON TerminalState snapshot (fallback for legacy daemons) to plain UTF-8 text. */
export function renderTerminalSnapshot(payload: Uint8Array): string {
  try {
    const state = JSON.parse(Buffer.from(payload).toString("utf8")) as {
      scrollback?: Array<Array<{ char?: string }>>;
      grid?: Array<Array<{ char?: string }>>;
    };
    const rows: string[] = [];
    const appendRows = (matrix?: Array<Array<{ char?: string }>>) => {
      if (!Array.isArray(matrix)) return;
      for (const row of matrix) {
        if (!Array.isArray(row)) continue;
        let line = "";
        for (const cell of row) line += typeof cell?.char === "string" ? cell.char : " ";
        rows.push(line.trimEnd());
      }
    };
    appendRows(state.scrollback);
    appendRows(state.grid);
    while (rows.length > 0 && rows[rows.length - 1] === "") rows.pop();
    return rows.length > 0 ? rows.join("\r\n") + "\r\n" : "";
  } catch {
    return "";
  }
}

function isIdAbbreviation(queryLower: string, idLower: string): boolean {
  const variable = idLower.startsWith("trm_") ? idLower.slice(4) : idLower;
  return variable.startsWith(queryLower) || (queryLower.length > 4 && idLower.startsWith(queryLower));
}

export interface ResolvableTerminal {
  id: string;
  label: string | null;
  name?: string;
  title?: string | null;
}

/** Resolves a terminal ID or label (exact ID, unique ID prefix, exact label/title/name, or unique partial match). */
export function resolveTerminalTarget<T extends ResolvableTerminal>(
  query: string,
  candidates: T[],
): { match: T | null; ambiguous: T[] } {
  const trimmed = query.trim();
  if (!trimmed || candidates.length === 0) return { match: null, ambiguous: [] };
  const lower = trimmed.toLowerCase();

  // 1. Exact ID match
  const exactId = candidates.find((c) => c.id === trimmed);
  if (exactId) return { match: exactId, ambiguous: [] };

  // 2. ID prefix match (supporting trm_ shorthand)
  const idPrefixes = candidates.filter((c) => isIdAbbreviation(lower, c.id.toLowerCase()));
  if (idPrefixes.length === 1) return { match: idPrefixes[0], ambiguous: [] };
  if (idPrefixes.length > 1) return { match: null, ambiguous: idPrefixes };

  // 3. Exact label, title, or name match (case-insensitive)
  const exactLabel = candidates.filter(
    (c) =>
      c.label?.toLowerCase() === lower ||
      c.title?.toLowerCase() === lower ||
      c.name?.toLowerCase() === lower,
  );
  if (exactLabel.length === 1) return { match: exactLabel[0], ambiguous: [] };
  if (exactLabel.length > 1) return { match: null, ambiguous: exactLabel };

  // 4. Partial label, title, or name match (case-insensitive)
  const partialLabel = candidates.filter(
    (c) =>
      c.label?.toLowerCase().includes(lower) ||
      c.title?.toLowerCase().includes(lower) ||
      c.name?.toLowerCase().includes(lower),
  );
  if (partialLabel.length === 1) return { match: partialLabel[0], ambiguous: [] };
  if (partialLabel.length > 1) return { match: null, ambiguous: partialLabel };

  return { match: null, ambiguous: [] };
}

function deriveTerminalStatus(info: DaemonTerminalInfo, exitCode: number | null): string {
  if (typeof info.status === "string" && info.status.length > 0) return info.status;
  if (exitCode !== null) return "exited";
  const state = info.activity?.state;
  if (state === "idle") return "idle";
  if (state === "attention") return "attention";
  return "running";
}

function effectiveLabel(info: DaemonTerminalInfo, meta?: TermMetaEntry): string | null {
  if (meta?.label && meta.label.length > 0) return meta.label;
  if (info.title && info.title.length > 0) return info.title;
  if (info.name && info.name.length > 0) return info.name;
  return null;
}

/** Classifies whether an active daemon terminal is an orphaned detached session. */
export function classifyOrphanTerminal(
  info: DaemonTerminalInfo,
  meta: TermMetaEntry | undefined,
  activeWorkspaceIds: Set<string> | null,
  checkAlive: (pid: number | null | undefined) => boolean = isProcessAlive,
): OrphanCandidate["reason"] | null {
  if (info.isScript === true) return null;

  // Actively attached sessions are never orphaned.
  if (info.attached === true) return null;
  if (typeof info.subscriberCount === "number" && info.subscriberCount > 0) return null;
  if (typeof info.attachedClients === "number" && info.attachedClients > 0) return null;
  if (meta?.attachedPid && checkAlive(meta.attachedPid)) return null;

  if (
    info.orphaned === true ||
    info.attached === false ||
    info.subscriberCount === 0 ||
    info.attachedClients === 0
  ) {
    return "daemon_orphaned";
  }

  if (meta?.attachedPid && !checkAlive(meta.attachedPid)) {
    return "dead_client";
  }

  if (activeWorkspaceIds !== null && info.workspaceId && !activeWorkspaceIds.has(info.workspaceId)) {
    return "missing_workspace";
  }

  if (meta?.detachedAt) {
    return "detached";
  }

  if (meta?.createdByHexu && !meta.attachedPid) {
    const status = deriveTerminalStatus(info, readExitCodeFile(meta.exitFile) ?? meta.exitCode);
    if (status === "idle" || status === "exited") {
      return "detached";
    }
  }

  return null;
}

function toListRow(
  info: DaemonTerminalInfo,
  meta: TermMetaEntry | undefined,
  activeWorkspaceIds: Set<string> | null,
): TermListRow {
  const exitCode =
    typeof info.exitCode === "number"
      ? info.exitCode
      : (readExitCodeFile(meta?.exitFile) ?? meta?.exitCode ?? null);
  const status = deriveTerminalStatus(info, exitCode);
  const attached =
    info.attached === true ||
    (typeof info.subscriberCount === "number" && info.subscriberCount > 0) ||
    (typeof info.attachedClients === "number" && info.attachedClients > 0) ||
    Boolean(meta?.attachedPid && isProcessAlive(meta.attachedPid));
  const orphanReason = classifyOrphanTerminal(info, meta, activeWorkspaceIds);
  return {
    id: info.id,
    label: effectiveLabel(info, meta),
    name: info.name ?? "",
    title: info.title ?? null,
    workspace_id: info.workspaceId ?? meta?.workspaceId ?? null,
    cwd: info.cwd ?? meta?.cwd ?? "",
    status,
    exit_code: exitCode,
    command: meta?.command ?? null,
    attached,
    orphaned: orphanReason !== null,
    created_at: info.createdAt ?? meta?.createdAt ?? null,
  };
}

function parseDaemonTerminals(raw: unknown): DaemonTerminalInfo[] {
  if (!Array.isArray(raw)) return [];
  const out: DaemonTerminalInfo[] = [];
  for (const item of raw) {
    if (!item || typeof item !== "object" || Array.isArray(item)) continue;
    const rec = item as Record<string, unknown>;
    if (typeof rec.id !== "string") continue;
    out.push({
      id: rec.id,
      name: typeof rec.name === "string" ? rec.name : "",
      cwd: typeof rec.cwd === "string" ? rec.cwd : "",
      workspaceId: typeof rec.workspaceId === "string" ? rec.workspaceId : undefined,
      title: typeof rec.title === "string" ? rec.title : undefined,
      createdAt: typeof rec.createdAt === "string" ? rec.createdAt : null,
      isScript: rec.isScript === true,
      activity:
        rec.activity && typeof rec.activity === "object"
          ? (rec.activity as DaemonTerminalInfo["activity"])
          : null,
      status: typeof rec.status === "string" ? rec.status : undefined,
      exitCode: typeof rec.exitCode === "number" ? rec.exitCode : undefined,
      attached: typeof rec.attached === "boolean" ? rec.attached : undefined,
      orphaned: typeof rec.orphaned === "boolean" ? rec.orphaned : undefined,
      subscriberCount: typeof rec.subscriberCount === "number" ? rec.subscriberCount : undefined,
      attachedClients: typeof rec.attachedClients === "number" ? rec.attachedClients : undefined,
    });
  }
  return out;
}

async function listDaemonTerminals(
  session: PaseoWsSession,
  workspaceId?: string,
): Promise<DaemonTerminalInfo[]> {
  const body: Record<string, unknown> = {};
  if (workspaceId) body.workspaceId = workspaceId;
  const payload = await session.request("list_terminals_request", body, "list_terminals_response");
  return parseDaemonTerminals(payload.terminals);
}

async function fetchActiveWorkspaceIds(session: PaseoWsSession): Promise<Set<string> | null> {
  try {
    const payload = await session.request(
      "fetch_workspaces_request",
      { includeBackground: true, page: { limit: 200 } },
      "fetch_workspaces_response",
      5_000,
    );
    const items = payload.workspaces;
    if (!Array.isArray(items)) return null;
    const ids = new Set<string>();
    for (const ws of items) {
      if (ws && typeof ws === "object" && typeof (ws as { id?: unknown }).id === "string") {
        ids.add((ws as { id: string }).id);
      }
    }
    return ids;
  } catch {
    return null;
  }
}

function formatTable(headers: string[], rows: string[][]): string {
  const widths = headers.map((h, i) => Math.max(h.length, ...rows.map((r) => (r[i] ?? "").length)));
  const fmt = (cols: string[]) =>
    cols.map((val, i) => (i === cols.length - 1 ? val : val.padEnd(widths[i]))).join("  ");
  return [fmt(headers), ...rows.map(fmt)].join("\n");
}

export function formatTermListText(rows: TermListRow[]): string {
  if (rows.length === 0) return "no active terminals";
  return formatTable(
    ["ID", "LABEL", "STATUS", "EXIT", "CWD", "WORKSPACE"],
    rows.map((r) => [
      r.id,
      r.label ?? "-",
      r.attached ? `${r.status}*` : r.status,
      r.exit_code === null ? "-" : String(r.exit_code),
      r.cwd || "-",
      r.workspace_id ?? "-",
    ]),
  );
}

/** `hexu term list [--workspace <id>] [--json]` */
export async function termList(
  options: TermBaseOptions & { workspace?: string },
): Promise<{ items: TermListRow[] }> {
  const session = await PaseoWsSession.connect({ home: options.home, host: options.host, readOnly: true });
  try {
    const terminals = await listDaemonTerminals(session, options.workspace);
    const store = loadTermMetaStore(options.home);
    const items = terminals.map((t) => toListRow(t, store.terminals[t.id], null));
    result({ items }, formatTermListText(items));
    return { items };
  } finally {
    session.close();
  }
}

export interface TermRunOptions extends TermBaseOptions {
  label?: string;
  cwd?: string;
  workspace?: string;
  command: string[];
}

export interface TermRunResult {
  id: string;
  label: string | null;
  name: string;
  workspace_id: string | null;
  cwd: string;
  command: string | null;
  status: string;
  exit_code: number | null;
}

/** `hexu term run [--label <name>] [--cwd <dir>] [--workspace <id>] [--] [cmd...]` */
export async function termRun(options: TermRunOptions): Promise<TermRunResult> {
  const session = await PaseoWsSession.connect({ home: options.home, host: options.host });
  try {
    const isRemote = session.target.isRemote;
    const cwd = isRemote
      ? (options.cwd ?? ".")
      : resolve(options.cwd ?? process.cwd());

    let workspaceId = options.workspace;
    if (!workspaceId) {
      const openPayload = await session.request("open_project_request", { cwd }, "open_project_response");
      const ws = openPayload.workspace as { id?: unknown } | null | undefined;
      if (typeof openPayload.error === "string" && openPayload.error.length > 0) {
        fail("daemon", `could not open workspace for ${cwd}: ${openPayload.error}`);
      }
      if (!ws || typeof ws.id !== "string") {
        fail("daemon", `daemon did not return a workspace for ${cwd}`, "pass --workspace <id>");
      }
      workspaceId = ws.id;
    }

    let exitFile: string | null = null;
    if (!isRemote && options.command.length > 0) {
      const dir = termExitsDir(options.home);
      mkdirSync(dir, { recursive: true, mode: 0o700 });
      exitFile = join(dir, `${Date.now()}-${randomBytes(6).toString("hex")}.exit`);
    }

    const wrapped = buildWrappedCommand(options.command, exitFile);
    const createBody: Record<string, unknown> = { cwd, workspaceId };
    if (options.label) createBody.name = options.label;
    if (wrapped.command) createBody.command = wrapped.command;
    if (wrapped.args && wrapped.args.length > 0) createBody.args = wrapped.args;

    const payload = await session.request("create_terminal_request", createBody, "create_terminal_response");
    if (typeof payload.error === "string" && payload.error.length > 0) {
      fail("daemon", `failed to start terminal: ${payload.error}`);
    }
    const term = payload.terminal as Record<string, unknown> | null | undefined;
    if (!term || typeof term.id !== "string") {
      fail("daemon", "daemon did not create a terminal");
    }

    const id = term.id;
    const name = typeof term.name === "string" ? term.name : (options.label ?? "");
    const label = options.label ?? (typeof term.title === "string" && term.title ? term.title : name || null);
    const actualCwd = typeof term.cwd === "string" ? term.cwd : cwd;
    const actualWorkspace = typeof term.workspaceId === "string" ? term.workspaceId : workspaceId;
    const commandText = options.command.length > 0 ? options.command.join(" ") : null;
    const now = new Date().toISOString();

    if (!isRemote) {
      updateTermMeta(options.home, id, () => ({
        id,
        label,
        workspaceId: actualWorkspace,
        cwd: actualCwd,
        command: commandText,
        exitFile,
        status: "running",
        exitCode: null,
        createdAt: now,
        finishedAt: null,
        attachedPid: null,
        attachedAt: null,
        detachedAt: null,
        createdByHexu: true,
      }));
    }

    const out: TermRunResult = {
      id,
      label,
      name,
      workspace_id: actualWorkspace,
      cwd: actualCwd,
      command: commandText,
      status: "running",
      exit_code: null,
    };
    const text = label && label !== id ? `${id} (${label})` : id;
    result(out, text);
    return out;
  } finally {
    session.close();
  }
}

async function resolveLiveTarget(
  session: PaseoWsSession,
  home: string,
  target: string,
): Promise<{ info: DaemonTerminalInfo; meta: TermMetaEntry | undefined; label: string | null }> {
  const live = await listDaemonTerminals(session);
  const store = loadTermMetaStore(home);
  const candidates = live.map((info) => ({
    info,
    meta: store.terminals[info.id],
    id: info.id,
    label: effectiveLabel(info, store.terminals[info.id]),
    name: info.name,
    title: info.title ?? null,
  }));
  const resolved = resolveTerminalTarget(target, candidates);
  if (resolved.match) {
    return { info: resolved.match.info, meta: resolved.match.meta, label: resolved.match.label };
  }
  if (resolved.ambiguous.length > 1) {
    const names = resolved.ambiguous.map((c) => (c.label ? `${c.id} (${c.label})` : c.id)).join(", ");
    fail("conflict", `terminal "${target}" matches multiple terminals: ${names}`, "specify a fuller terminal ID");
  }
  fail("not_found", `no active terminal matches "${target}"`, "list terminals with: hexu term list");
}

function findStoredTarget(home: string, target: string): TermMetaEntry | null {
  const store = loadTermMetaStore(home);
  const entries = Object.values(store.terminals).sort((a, b) => b.createdAt.localeCompare(a.createdAt));
  const resolved = resolveTerminalTarget(
    target,
    entries.map((entry) => ({
      entry,
      id: entry.id,
      label: entry.label,
      name: entry.label ?? "",
      title: entry.label,
    })),
  );
  if (resolved.match) return resolved.match.entry;
  // If multiple historical runs shared a label, pick the most recent one.
  const exactLabel = entries.find((entry) => entry.label?.toLowerCase() === target.trim().toLowerCase());
  return exactLabel ?? null;
}

async function waitForExitFileCode(exitFile: string | null | undefined, maxWaitMs = 250): Promise<number | null> {
  if (!exitFile) return null;
  const deadline = Date.now() + maxWaitMs;
  while (true) {
    const code = readExitCodeFile(exitFile);
    if (code !== null) return code;
    if (Date.now() >= deadline) return null;
    await new Promise((r) => setTimeout(r, 20));
  }
}

export interface TermWaitResult {
  id: string;
  label: string | null;
  status: "exited";
  exit_code: number;
}

/** `hexu term wait <id-or-label> [--timeout <sec>]` */
export async function termWait(
  options: TermBaseOptions & { target: string; timeoutSec?: number },
): Promise<TermWaitResult> {
  const session = await PaseoWsSession.connect({ home: options.home, host: options.host, readOnly: true });
  try {
    const live = await listDaemonTerminals(session);
    const store = loadTermMetaStore(options.home);
    const candidates = live.map((info) => ({
      info,
      meta: store.terminals[info.id],
      id: info.id,
      label: effectiveLabel(info, store.terminals[info.id]),
      name: info.name,
      title: info.title ?? null,
    }));
    const resolved = resolveTerminalTarget(options.target, candidates);

    // Handle commands that already finished before `hexu term wait` started.
    if (!resolved.match) {
      if (resolved.ambiguous.length > 1) {
        const names = resolved.ambiguous.map((c) => (c.label ? `${c.id} (${c.label})` : c.id)).join(", ");
        fail("conflict", `terminal "${options.target}" matches multiple terminals: ${names}`, "specify a fuller terminal ID");
      }
      const stored = findStoredTarget(options.home, options.target);
      if (!stored) {
        fail("not_found", `no terminal matches "${options.target}"`, "list terminals with: hexu term list");
      }
      const code = (await waitForExitFileCode(stored.exitFile, 150)) ?? stored.exitCode ?? 0;
      updateTermMeta(options.home, stored.id, (prev) =>
        prev ? { ...prev, status: "exited", exitCode: code, finishedAt: prev.finishedAt ?? new Date().toISOString() } : null,
      );
      const out: TermWaitResult = { id: stored.id, label: stored.label, status: "exited", exit_code: code };
      result(out, `${stored.id}${stored.label ? ` (${stored.label})` : ""} exited with code ${code}`);
      return out;
    }

    const { info, meta, label } = resolved.match;
    const terminalId = info.id;

    const exitOutcome = await new Promise<{ exitCode: number | null; error?: string }>((resolveWait, rejectWait) => {
      let finished = false;
      let timeoutHandle: ReturnType<typeof setTimeout> | undefined;

      const onSignal = () => {
        if (finished) return;
        finished = true;
        cleanup();
        session.close(1000, "interrupted");
        resolveWait({ exitCode: 130 });
      };

      const finish = (outcome: { exitCode: number | null; error?: string }) => {
        if (finished) return;
        finished = true;
        cleanup();
        resolveWait(outcome);
      };

      const failWait = (err: Error) => {
        if (finished) return;
        finished = true;
        cleanup();
        rejectWait(err);
      };

      const offMsg = session.onSessionMessage((msg) => {
        const payload = msg.payload ?? {};
        if (msg.type === "terminal_stream_exit" && payload.terminalId === terminalId) {
          const exitCode = typeof payload.exitCode === "number" ? payload.exitCode : null;
          const error = typeof payload.error === "string" ? payload.error : undefined;
          finish({ exitCode, error });
          return;
        }
        if (msg.type === "terminals_changed") {
          const list = parseDaemonTerminals(payload.terminals);
          if (!list.some((t) => t.id === terminalId)) {
            finish({ exitCode: null });
          }
        }
      });

      const offClose = session.onClose(() => {
        failWait(new Error("daemon connection closed before terminal finished"));
      });

      process.on("SIGINT", onSignal);
      process.on("SIGTERM", onSignal);

      if (options.timeoutSec !== undefined) {
        timeoutHandle = setTimeout(() => {
          if (finished) return;
          finished = true;
          cleanup();
          session.close(1000, "timeout");
          rejectWait(Object.assign(new Error(`timed out waiting for ${terminalId} after ${options.timeoutSec}s`), { isTimeout: true }));
        }, options.timeoutSec * 1000);
      }

      const cleanup = () => {
        if (timeoutHandle !== undefined) clearTimeout(timeoutHandle);
        offMsg();
        offClose();
        process.off("SIGINT", onSignal);
        process.off("SIGTERM", onSignal);
      };

      // Subscribe both to the terminal stream (live-only, zero snapshot overhead) and directory updates.
      void session
        .request(
          "subscribe_terminal_request",
          { terminalId, restore: { mode: "live" } },
          "subscribe_terminal_response",
        )
        .then((subPayload) => {
          if (typeof subPayload.error === "string" && subPayload.error.length > 0) {
            if (subPayload.error.toLowerCase().includes("not found")) {
              finish({ exitCode: null });
            } else {
              failWait(new Error(subPayload.error));
            }
          }
        })
        .catch(() => {
          // Directory subscription handles exit if stream subscribe raced with exit.
        });

      session.send({
        type: "subscribe_terminals_request",
        requestId: session.nextRequestId("sub-terms"),
        ...(info.workspaceId ? { workspaceId: info.workspaceId } : {}),
      });
    }).catch((err: unknown) => {
      if (err && typeof err === "object" && (err as { isTimeout?: boolean }).isTimeout) {
        fail("timeout", (err as Error).message);
      }
      fail("daemon", err instanceof Error ? err.message : String(err));
    });

    if (exitOutcome.error) {
      fail("daemon", `terminal stream failed for ${terminalId}: ${exitOutcome.error}`);
    }

    const fileCode = await waitForExitFileCode(meta?.exitFile, 250);
    const finalCode = exitOutcome.exitCode ?? fileCode ?? meta?.exitCode ?? 0;

    updateTermMeta(options.home, terminalId, (prev) =>
      prev
        ? { ...prev, status: "exited", exitCode: finalCode, finishedAt: new Date().toISOString() }
        : {
            id: terminalId,
            label,
            workspaceId: info.workspaceId ?? null,
            cwd: info.cwd,
            command: null,
            exitFile: null,
            status: "exited",
            exitCode: finalCode,
            createdAt: info.createdAt ?? new Date().toISOString(),
            finishedAt: new Date().toISOString(),
            attachedPid: null,
            attachedAt: null,
            detachedAt: null,
            createdByHexu: false,
          },
    );

    const out: TermWaitResult = { id: terminalId, label, status: "exited", exit_code: finalCode };
    result(out, `${terminalId}${label ? ` (${label})` : ""} exited with code ${finalCode}`);
    return out;
  } finally {
    session.close();
  }
}

export interface TermCaptureResult {
  id: string;
  label: string | null;
  lines: string[];
  total_lines: number;
  raw: boolean;
}

/** `hexu term capture <id-or-label> [--lines <N>] [--raw]` */
export async function termCapture(
  options: TermBaseOptions & { target: string; lines?: number; raw?: boolean },
): Promise<TermCaptureResult> {
  const session = await PaseoWsSession.connect({ home: options.home, host: options.host, readOnly: true });
  try {
    const { info, label } = await resolveLiveTarget(session, options.home, options.target);
    const raw = options.raw === true;
    let lines: string[] = [];
    let totalLines = 0;

    if (options.lines !== 0) {
      const reqBody: Record<string, unknown> = {
        terminalId: info.id,
        stripAnsi: !raw,
      };
      if (options.lines !== undefined && options.lines > 0) {
        reqBody.start = -options.lines;
      }
      const payload = await session.request("capture_terminal_request", reqBody, "capture_terminal_response");
      lines = Array.isArray(payload.lines) ? payload.lines.map((l) => String(l)) : [];
      totalLines = typeof payload.totalLines === "number" ? payload.totalLines : lines.length;
      if (options.lines !== undefined && options.lines > 0 && lines.length > options.lines) {
        lines = lines.slice(-options.lines);
      }
    }

    const out: TermCaptureResult = {
      id: info.id,
      label,
      lines,
      total_lines: totalLines,
      raw,
    };
    const text = lines.length > 0 ? lines.join("\n") + "\n" : "";
    result(out, text, false);
    return out;
  } finally {
    session.close();
  }
}

export interface TermSendResult {
  id: string;
  label: string | null;
  bytes_sent: number;
}

/** `hexu term send <id-or-label> <text...>` */
export async function termSend(
  options: TermBaseOptions & { target: string; text: string[]; literal?: boolean },
): Promise<TermSendResult> {
  const session = await PaseoWsSession.connect({ home: options.home, host: options.host });
  try {
    const { info, label } = await resolveLiveTarget(session, options.home, options.target);
    const data = expandKeyTokens(options.text, options.literal === true);
    session.send({
      type: "terminal_input",
      terminalId: info.id,
      message: { type: "input", data },
    });
    // Ensure the daemon received and processed the preceding input frame before closing.
    await session.flush();
    const bytesSent = Buffer.byteLength(data, "utf8");
    const out: TermSendResult = { id: info.id, label, bytes_sent: bytesSent };
    result(out, `sent ${bytesSent} bytes to ${info.id}${label ? ` (${label})` : ""}`);
    return out;
  } finally {
    session.close();
  }
}

export interface TermKillSingleResult {
  id: string;
  label: string | null;
  killed: boolean;
}

export interface TermKillOrphansResult {
  orphans: true;
  dry_run: boolean;
  killed_count: number;
  items: Array<OrphanCandidate & { killed: boolean }>;
}

/** `hexu term kill <id-or-label>` or `hexu term kill --orphans [--dry-run] [--workspace <id>]` */
export async function termKill(
  options: TermBaseOptions & { target?: string; orphans?: boolean; dryRun?: boolean; workspace?: string },
): Promise<TermKillSingleResult | TermKillOrphansResult> {
  if (options.orphans && options.target) {
    fail("usage", "cannot combine <target> with --orphans", "use either: hexu term kill <target> or hexu term kill --orphans");
  }
  if (!options.orphans && !options.target) {
    fail("usage", "missing <target> or --orphans", "usage: hexu term kill <target> or hexu term kill --orphans");
  }

  const session = await PaseoWsSession.connect({ home: options.home, host: options.host });
  try {
    if (!options.orphans) {
      const { info, label } = await resolveLiveTarget(session, options.home, options.target!);
      const payload = await session.request(
        "kill_terminal_request",
        { terminalId: info.id },
        "kill_terminal_response",
      );
      if (payload.success === false) {
        fail("daemon", `failed to kill terminal ${info.id}`);
      }
      updateTermMeta(options.home, info.id, (prev) =>
        prev
          ? {
              ...prev,
              status: "killed",
              attachedPid: null,
              finishedAt: new Date().toISOString(),
            }
          : null,
      );
      const out: TermKillSingleResult = { id: info.id, label, killed: true };
      result(out, `killed ${info.id}${label ? ` (${label})` : ""}`);
      return out;
    }

    const dryRun = options.dryRun === true;
    const terminals = await listDaemonTerminals(session, options.workspace);
    const activeWorkspaces = await fetchActiveWorkspaceIds(session);
    const store = loadTermMetaStore(options.home);

    const candidates: OrphanCandidate[] = [];
    for (const info of terminals) {
      const meta = store.terminals[info.id];
      const reason = classifyOrphanTerminal(info, meta, activeWorkspaces);
      if (reason !== null) {
        candidates.push({
          id: info.id,
          label: effectiveLabel(info, meta),
          workspace_id: info.workspaceId ?? meta?.workspaceId ?? null,
          cwd: info.cwd,
          reason,
        });
      }
    }

    const items: Array<OrphanCandidate & { killed: boolean }> = [];
    let killedCount = 0;
    for (const candidate of candidates) {
      if (dryRun) {
        items.push({ ...candidate, killed: false });
        continue;
      }
      const payload = await session.request(
        "kill_terminal_request",
        { terminalId: candidate.id },
        "kill_terminal_response",
      );
      const killed = payload.success !== false;
      if (killed) {
        killedCount++;
        updateTermMeta(options.home, candidate.id, () => null);
      }
      items.push({ ...candidate, killed });
    }

    const out: TermKillOrphansResult = {
      orphans: true,
      dry_run: dryRun,
      killed_count: killedCount,
      items,
    };
    const verb = dryRun ? "would kill" : "killed";
    const text =
      items.length === 0
        ? "no orphaned terminals found"
        : items
            .map((item) => `${verb} ${item.id}${item.label ? ` (${item.label})` : ""} [${item.reason}]`)
            .join("\n");
    result(out, text);
    return out;
  } finally {
    session.close();
  }
}

export interface TermAttachOptions extends TermBaseOptions {
  target: string;
  /** Optional injection hooks for unit testing without mutating real process stdio. */
  stdin?: NodeJS.ReadableStream & { isTTY?: boolean; setRawMode?: (mode: boolean) => void };
  stdout?: NodeJS.WritableStream & { isTTY?: boolean; columns?: number; rows?: number };
  reconnectMaxMs?: number;
}

export interface TermAttachResult {
  id: string;
  label: string | null;
  detached: boolean;
  exit_code: number;
  reconnects: number;
}

function getTerminalSize(
  stdout: { columns?: number; rows?: number },
): { rows: number; cols: number } {
  const cols = typeof stdout.columns === "number" && stdout.columns > 0 ? Math.floor(stdout.columns) : 80;
  const rows = typeof stdout.rows === "number" && stdout.rows > 0 ? Math.floor(stdout.rows) : 24;
  return { rows, cols };
}

/**
 * Eternal Terminal-inspired interactive attach (`hexu term attach <id-or-label>`).
 * Supports raw TTY pass-through, live window resize forwarding, Ctrl-] clean detach,
 * and automatic reconnection across transient disconnects or daemon restarts.
 */
export async function termAttach(options: TermAttachOptions): Promise<TermAttachResult> {
  const stdin = options.stdin ?? (process.stdin as unknown as NonNullable<TermAttachOptions["stdin"]>);
  const stdout = options.stdout ?? (process.stdout as unknown as NonNullable<TermAttachOptions["stdout"]>);
  const reconnectMaxMs = options.reconnectMaxMs ?? ATTACH_RECONNECT_MAX_MS;

  let session = await PaseoWsSession.connect({ home: options.home, host: options.host });
  let terminalId = "";
  let label: string | null = null;
  let meta: TermMetaEntry | undefined;

  try {
    const resolved = await resolveLiveTarget(session, options.home, options.target);
    terminalId = resolved.info.id;
    label = resolved.label;
    meta = resolved.meta;
  } catch (err) {
    session.close();
    throw err;
  }

  const displayName = label && label !== terminalId ? `${label} (${terminalId})` : terminalId;

  // Record attachment PID so `hexu term kill --orphans` knows this session is actively attached.
  updateTermMeta(options.home, terminalId, (prev) => ({
    id: terminalId,
    label: prev?.label ?? label,
    workspaceId: prev?.workspaceId ?? null,
    cwd: prev?.cwd ?? "",
    command: prev?.command ?? null,
    exitFile: prev?.exitFile ?? null,
    status: "running",
    exitCode: null,
    createdAt: prev?.createdAt ?? new Date().toISOString(),
    finishedAt: null,
    attachedPid: process.pid,
    attachedAt: new Date().toISOString(),
    detachedAt: null,
    createdByHexu: prev?.createdByHexu ?? false,
  }));

  let rawModeEnabled = false;
  if (stdin.isTTY && typeof stdin.setRawMode === "function") {
    try {
      stdin.setRawMode(true);
      rawModeEnabled = true;
    } catch {
      rawModeEnabled = false;
    }
  }
  if (typeof stdin.resume === "function") stdin.resume();

  let currentSlot = -1;
  let detached = false;
  let exited = false;
  let exitCode = 0;
  let reconnects = 0;

  const sendResize = (intent: "claim" | "update") => {
    if (!session.isOpen) return;
    const size = getTerminalSize(stdout);
    if (currentSlot >= 0) {
      session.sendBinary(
        encodeTerminalBinaryFrame(
          TERMINAL_STREAM_OPCODE.Resize,
          currentSlot,
          JSON.stringify({ rows: size.rows, cols: size.cols, intent }),
        ),
      );
    } else {
      session.send({
        type: "terminal_input",
        terminalId,
        message: { type: "resize", rows: size.rows, cols: size.cols, intent },
      });
    }
  };

  const sendInputBytes = (bytes: Uint8Array) => {
    if (!session.isOpen || bytes.byteLength === 0) return;
    if (currentSlot >= 0) {
      session.sendBinary(encodeTerminalBinaryFrame(TERMINAL_STREAM_OPCODE.Input, currentSlot, bytes));
    } else {
      session.send({
        type: "terminal_input",
        terminalId,
        message: { type: "input", data: Buffer.from(bytes).toString("utf8") },
      });
    }
  };

  const subscribeCurrentSession = async (isReconnect: boolean): Promise<number> => {
    const size = getTerminalSize(stdout);
    const subPayload = await session.request(
      "subscribe_terminal_request",
      {
        terminalId,
        restore: {
          mode: isReconnect ? "visible-snapshot" : "full-snapshot",
          size,
        },
      },
      "subscribe_terminal_response",
    );
    if (typeof subPayload.error === "string" && subPayload.error.length > 0) {
      throw new Error(subPayload.error);
    }
    const slot = typeof subPayload.slot === "number" ? subPayload.slot : 0;
    currentSlot = slot;
    sendResize("claim");
    return slot;
  };

  let stopSessionLoop: (() => void) | null = null;

  const onStdinData = (rawChunk: Buffer | string) => {
    const chunk = typeof rawChunk === "string" ? Buffer.from(rawChunk, "utf8") : rawChunk;
    const { before, detached: hitDetach } = splitDetachByte(chunk, DETACH_BYTE);
    if (before.byteLength > 0) sendInputBytes(before);
    if (hitDetach) {
      detached = true;
      stopSessionLoop?.();
    }
  };

  const onStdinEnd = () => {
    if (!stdin.isTTY) {
      detached = true;
      stopSessionLoop?.();
    }
  };

  const onResize = () => sendResize("update");
  const onSigTerm = () => {
    detached = true;
    stopSessionLoop?.();
  };

  stdin.on("data", onStdinData);
  stdin.on("end", onStdinEnd);
  stdout.on("resize", onResize);
  if (process.platform !== "win32") process.on("SIGWINCH", onResize);
  process.on("SIGTERM", onSigTerm);

  try {
    note(`attached to ${displayName} (detach with Ctrl-])`);

    while (!detached && !exited) {
      const earlyBinary: Uint8Array[] = [];
      let roundDone = false;
      let finishRoundFn: ((status: "detached" | "exited" | "disconnected") => void) | null = null;
      let pendingStatus: "detached" | "exited" | "disconnected" | null = null;

      const handleBinary = (bytes: Uint8Array) => {
        if (currentSlot < 0) {
          earlyBinary.push(bytes);
          return;
        }
        const frame = decodeTerminalBinaryFrame(bytes);
        if (!frame || frame.slot !== currentSlot) return;
        if (
          frame.opcode === TERMINAL_STREAM_OPCODE.Output ||
          frame.opcode === TERMINAL_STREAM_OPCODE.Restore ||
          frame.opcode === TERMINAL_STREAM_OPCODE.ReplayData
        ) {
          if (frame.payload.byteLength > 0) {
            stdout.write(Buffer.from(frame.payload.buffer, frame.payload.byteOffset, frame.payload.byteLength));
          }
        } else if (frame.opcode === TERMINAL_STREAM_OPCODE.Snapshot) {
          const text = renderTerminalSnapshot(frame.payload);
          if (text.length > 0) stdout.write(text);
        }
      };

      const signalRound = (status: "detached" | "exited" | "disconnected") => {
        if (roundDone) return;
        roundDone = true;
        if (finishRoundFn) finishRoundFn(status);
        else pendingStatus = status;
      };

      // Attach stream listeners BEFORE sending subscribe_terminal_request so initial
      // restore/replay frames arriving in the same TCP read are never missed.
      const offBin = session.onBinaryFrame(handleBinary);
      const offMsg = session.onSessionMessage((msg) => {
        if (msg.type === "terminal_stream_exit" && msg.payload?.terminalId === terminalId) {
          if (typeof msg.payload.exitCode === "number") exitCode = msg.payload.exitCode;
          exited = true;
          signalRound("exited");
        }
      });
      const offClose = session.onClose(() => {
        signalRound(detached ? "detached" : exited ? "exited" : "disconnected");
      });

      const triggerDetach = () => signalRound("detached");
      stopSessionLoop = triggerDetach;

      let round: "detached" | "exited" | "disconnected";
      try {
        try {
          await subscribeCurrentSession(reconnects > 0);
          for (const queued of earlyBinary.splice(0)) handleBinary(queued);
        } catch (err) {
          const message = err instanceof Error ? err.message : String(err);
          if (message.toLowerCase().includes("not found")) {
            exited = true;
            signalRound("exited");
          } else {
            signalRound("disconnected");
          }
        }

        round = await new Promise<"detached" | "exited" | "disconnected">((resolveRound) => {
          if (pendingStatus !== null) {
            resolveRound(pendingStatus);
            return;
          }
          if (detached) {
            resolveRound("detached");
            return;
          }
          finishRoundFn = resolveRound;
        });
      } finally {
        offBin();
        offMsg();
        offClose();
        if (stopSessionLoop === triggerDetach) stopSessionLoop = null;
      }

      if (round === "detached" || round === "exited") break;

      // Unexpected disconnect: attempt bounded Eternal Terminal-style reconnection.
      currentSlot = -1;
      const deadline = Date.now() + reconnectMaxMs;
      let delayMs = 200;
      let reconnected = false;
      note(`\r\nconnection lost to ${displayName}; reconnecting...`);

      while (!detached && Date.now() < deadline) {
        await new Promise((r) => setTimeout(r, delayMs));
        if (detached) break;
        try {
          const next = await PaseoWsSession.connect({
            home: options.home,
            host: options.host,
            connectTimeoutMs: 2_500,
          });
          // Confirm the terminal is still alive on the daemon.
          const live = await listDaemonTerminals(next);
          if (!live.some((t) => t.id === terminalId)) {
            next.close();
            exited = true;
            break;
          }
          session = next;
          reconnects++;
          reconnected = true;
          note(`\r\nreattached to ${displayName}`);
          break;
        } catch {
          delayMs = Math.min(delayMs * 2, 2_000);
        }
      }

      if (!reconnected) {
        if (!exited && !detached) {
          fail("unavailable", `lost connection to terminal ${displayName} and could not reconnect`);
        }
        break;
      }
    }

    if (detached && session.isOpen) {
      session.send({ type: "unsubscribe_terminal_request", terminalId });
      await session.flush(500);
    }

    if (exited) {
      const fileCode = await waitForExitFileCode(meta?.exitFile, 200);
      if (fileCode !== null) exitCode = fileCode;
    }

    updateTermMeta(options.home, terminalId, (prev) =>
      prev
        ? {
            ...prev,
            attachedPid: null,
            detachedAt: detached ? new Date().toISOString() : prev.detachedAt,
            status: exited ? "exited" : prev.status,
            exitCode: exited ? exitCode : prev.exitCode,
            finishedAt: exited ? new Date().toISOString() : prev.finishedAt,
          }
        : null,
    );

    const out: TermAttachResult = {
      id: terminalId,
      label,
      detached,
      exit_code: exitCode,
      reconnects,
    };

    if (detached) {
      note(`\r\ndetached from ${displayName}`);
      if (outputFormat() === "json" && !stdout.isTTY) {
        console.log(JSON.stringify(out));
      }
    }

    return out;
  } finally {
    stdin.off("data", onStdinData);
    stdin.off("end", onStdinEnd);
    stdout.off("resize", onResize);
    if (process.platform !== "win32") process.off("SIGWINCH", onResize);
    process.off("SIGTERM", onSigTerm);
    if (rawModeEnabled && typeof stdin.setRawMode === "function") {
      try {
        stdin.setRawMode(false);
      } catch {
        // Ignore TTY restore error if terminal already closed.
      }
    }
    if (typeof stdin.pause === "function") stdin.pause();
    session.close();
  }
}
