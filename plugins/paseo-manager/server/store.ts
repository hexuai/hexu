import { randomUUID } from "node:crypto";
import { chmod, mkdir, open, readFile, rename, unlink } from "node:fs/promises";
import path from "node:path";
import { z } from "zod";
import {
  DEFAULT_MANAGER_NAME,
  MAX_MANAGER_NAME_LENGTH,
  memoryCategorySchema,
  memoryEntrySchema,
  type MemoryCategory,
  type MemoryEntry,
  type MemoryMatch,
} from "../shared/contracts";

export const MAX_MEMORY_ENTRIES = 200;
export const OPEN_REQUESTS_KEY = "open-requests";
export const MEMORY_SUMMARY_OPEN_REQUESTS_MAX_CHARS = 4000;
export const MEMORY_SUMMARY_NOTE_MAX_CHARS = 500;
export const MEMORY_SUMMARY_CUT_MARKER = "… (cut, use manager_memory_recall)";
export const MEMORY_SUMMARY_TOTAL_MAX_CHARS = 8000;

function normalizeLineBreaks(text: string): string {
  return text.replace(/\r\n?|\u2028|\u2029/g, "\n");
}

function sanitizeInline(text: string): string {
  return text.replace(/\s+/g, " ").trim();
}

function truncateValue(value: string, maxChars: number): string {
  if (value.length <= maxChars) return value;
  const keep = Math.max(0, maxChars - MEMORY_SUMMARY_CUT_MARKER.length);
  return `${value.slice(0, keep)}${MEMORY_SUMMARY_CUT_MARKER}`;
}

function formatIndentedBlock(header: string, value: string): string {
  const lines = value.split("\n").map((line) => (line.length > 0 ? `  | ${line}` : "  |"));
  return `${header}\n${lines.join("\n")}`;
}

function formatOpenRequestsEntry(
  header: string,
  rawValue: string,
  maxTotalChars: number,
): string {
  const normalized = normalizeLineBreaks(rawValue);
  const value = truncateValue(normalized, MEMORY_SUMMARY_OPEN_REQUESTS_MAX_CHARS);
  const formatted = formatIndentedBlock(header, value);
  if (formatted.length <= maxTotalChars) {
    return formatted;
  }

  // Many short lines can expand past maxTotalChars once each line is prefixed.
  const lines = formatted.split("\n");
  const kept: string[] = [];
  let len = 0;
  const suffix = `\n  | ${MEMORY_SUMMARY_CUT_MARKER}`;
  for (const line of lines) {
    const addition = (kept.length === 0 ? 0 : 1) + line.length;
    if (len + addition + suffix.length > maxTotalChars) {
      break;
    }
    kept.push(line);
    len += addition;
  }
  if (kept.length === 0) {
    return `${header}${suffix}`.slice(0, maxTotalChars);
  }
  return `${kept.join("\n")}${suffix}`;
}

export function normalizeManagerName(raw?: string | null): string {
  const collapsed = (raw ?? "").replace(/\s+/g, " ").trim();
  if (!collapsed) return DEFAULT_MANAGER_NAME;
  return collapsed.slice(0, MAX_MANAGER_NAME_LENGTH).trim() || DEFAULT_MANAGER_NAME;
}

export interface PersistedManagerState {
  version: 1;
  name: string;
  agentId: string | null;
  workspaceId: string | null;
  pinned: boolean;
  provider: string | null;
  model: string | null;
  updatedAt: string | null;
}

interface PersistedMemoryFile {
  version: 1;
  entries: MemoryEntry[];
}

const persistedStateSchema = z.object({
  version: z.literal(1),
  name: z.string().optional(),
  agentId: z.string().nullable().default(null),
  workspaceId: z.string().nullable().default(null),
  pinned: z.boolean().default(true),
  provider: z.string().nullable().default(null),
  model: z.string().nullable().default(null),
  updatedAt: z.string().nullable().default(null),
});

const persistedMemorySchema = z.object({
  version: z.literal(1),
  entries: z.array(z.unknown()).default([]),
});

const IS_WIN = process.platform === "win32";

export function defaultManagerState(): PersistedManagerState {
  return {
    version: 1,
    name: DEFAULT_MANAGER_NAME,
    agentId: null,
    workspaceId: null,
    pinned: true,
    provider: null,
    model: null,
    updatedAt: null,
  };
}

function cloneState(state: PersistedManagerState): PersistedManagerState {
  return { ...state };
}

function cloneEntry(entry: MemoryEntry): MemoryEntry {
  return {
    key: entry.key,
    value: entry.value,
    category: entry.category,
    tags: [...entry.tags],
    ...(entry.source !== undefined ? { source: entry.source } : {}),
    createdAt: entry.createdAt,
    updatedAt: entry.updatedAt,
  };
}

export function normalizeMemoryKey(raw: string): string {
  return raw
    .trim()
    .toLowerCase()
    .replace(/\s+/g, "_")
    .replace(/[^a-z0-9._:/-]/g, "")
    .slice(0, 160);
}

function normalizeTags(tags: readonly string[]): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of tags) {
    const clean = raw.trim().toLowerCase().slice(0, 60);
    if (!clean || seen.has(clean)) continue;
    seen.add(clean);
    out.push(clean);
    if (out.length >= 20) break;
  }
  return out;
}

function tokenize(text: string): string[] {
  const parts = text
    .toLowerCase()
    .split(/[^a-z0-9_./-]+/)
    .map((part) => part.trim())
    .filter((part) => part.length > 0);
  const unique: string[] = [];
  const seen = new Set<string>();
  for (const part of parts) {
    if (seen.has(part)) continue;
    seen.add(part);
    unique.push(part);
  }
  return unique;
}

export function scoreMemoryEntry(
  entry: MemoryEntry,
  options: {
    query?: string;
    category?: MemoryCategory;
    tags?: readonly string[];
  },
): number {
  if (options.category && entry.category !== options.category) {
    return 0;
  }

  const wantedTags = normalizeTags(options.tags ?? []);
  let tagScore = 0;
  if (wantedTags.length > 0) {
    const entryTags = new Set(entry.tags);
    let matchedTags = 0;
    for (const tag of wantedTags) {
      if (entryTags.has(tag)) matchedTags += 1;
    }
    if (matchedTags === 0) return 0;
    tagScore = matchedTags * 25;
  }

  const rawQuery = (options.query ?? "").trim().toLowerCase();
  if (!rawQuery) {
    return 10 + tagScore;
  }

  const keyLower = entry.key.toLowerCase();
  const valueLower = entry.value.toLowerCase();
  const categoryLower = entry.category.toLowerCase();
  const tokens = tokenize(rawQuery);

  let score = tagScore;
  if (keyLower === rawQuery) score += 120;
  else if (keyLower.includes(rawQuery)) score += 60;
  if (valueLower.includes(rawQuery)) score += 40;

  let matchedTokens = 0;
  for (const token of tokens) {
    let tokenHit = false;
    if (keyLower.includes(token)) {
      score += 30;
      tokenHit = true;
    }
    if (entry.tags.some((tag) => tag === token || tag.includes(token))) {
      score += 24;
      tokenHit = true;
    }
    if (categoryLower === token) {
      score += 15;
      tokenHit = true;
    }
    if (valueLower.includes(token)) {
      score += 12;
      tokenHit = true;
    }
    if (tokenHit) matchedTokens += 1;
  }

  if (tokens.length > 0 && matchedTokens === 0) {
    return 0;
  }
  if (tokens.length > 1 && matchedTokens === tokens.length) {
    score += 20;
  }

  return score;
}

async function writePrivateAtomic(dir: string, filePath: string, data: unknown): Promise<void> {
  await writePrivateBytes(dir, filePath, `${JSON.stringify(data, null, 2)}\n`);
}

async function writePrivateBytes(dir: string, filePath: string, body: string): Promise<void> {
  await mkdir(dir, { recursive: true, mode: 0o700 });
  if (!IS_WIN) {
    await chmod(dir, 0o700).catch(() => {});
  }
  const temp = `${filePath}.${randomUUID()}.tmp`;
  try {
    const file = await open(temp, "wx", 0o600);
    try {
      await file.writeFile(body, "utf8");
      await file.sync();
    } finally {
      await file.close();
    }
    await rename(temp, filePath);
    await syncDirectory(dir);
  } catch (error) {
    await unlink(temp).catch(() => {});
    throw error;
  }
}

async function syncDirectory(dir: string): Promise<void> {
  if (IS_WIN) return;
  const handle = await open(dir, "r");
  try {
    await handle.sync();
  } finally {
    await handle.close();
  }
}

function brokenPath(filePath: string): string {
  return `${filePath}.broken.${Date.now()}-${randomUUID()}`;
}

async function quarantine(filePath: string): Promise<void> {
  const broken = brokenPath(filePath);
  await rename(filePath, broken);
  if (!IS_WIN) await chmod(broken, 0o600);
  await syncDirectory(path.dirname(filePath));
}

async function parseStore(filePath: string, raw: string): Promise<unknown> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    await quarantine(filePath);
    return undefined;
  }
  if (parsed && typeof parsed === "object" && "version" in parsed
      && typeof parsed.version === "number" && parsed.version > 1) {
    throw new Error(`Unsupported store version ${parsed.version} in ${filePath}`);
  }
  return parsed;
}

export class ManagerStore {
  private readonly statePath: string;
  private readonly memoryPath: string;
  private readonly maxMemories: number;
  private stateCache: PersistedManagerState | null = null;
  private memoryCache: MemoryEntry[] | null = null;
  private memoryRevision = 0;
  private queue: Promise<unknown> = Promise.resolve();

  getMemoryRevision(): number {
    return this.memoryRevision;
  }

  get agentDirectory(): string {
    return path.join(this.dataDir, "manager");
  }

  constructor(
    private readonly dataDir: string,
    options: { maxMemories?: number } = {},
  ) {
    this.statePath = path.join(dataDir, "state.json");
    this.memoryPath = path.join(dataDir, "memory.json");
    this.maxMemories = Math.max(1, options.maxMemories ?? MAX_MEMORY_ENTRIES);
  }

  private ordered<T>(run: () => Promise<T>): Promise<T> {
    const next = this.queue.then(run, run);
    this.queue = next.then(
      () => undefined,
      () => undefined,
    );
    return next;
  }

  private async readStateFromDisk(): Promise<PersistedManagerState> {
    let raw: string;
    try {
      raw = await readFile(this.statePath, "utf8");
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") {
        return defaultManagerState();
      }
      throw error;
    }
    const document = await parseStore(this.statePath, raw);
    if (document === undefined) return defaultManagerState();
    try {
      const parsed = persistedStateSchema.parse(document);
      return {
        version: 1,
        name: normalizeManagerName(parsed.name),
        agentId: parsed.agentId,
        workspaceId: parsed.workspaceId,
        pinned: parsed.pinned,
        provider: parsed.provider,
        model: parsed.model,
        updatedAt: parsed.updatedAt,
      };
    } catch {
      await quarantine(this.statePath);
      return defaultManagerState();
    }
  }

  private async readMemoriesFromDisk(): Promise<MemoryEntry[]> {
    let raw: string;
    try {
      raw = await readFile(this.memoryPath, "utf8");
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") {
        return [];
      }
      throw error;
    }
    const document = await parseStore(this.memoryPath, raw);
    if (document === undefined) return [];
    const parsed = persistedMemorySchema.safeParse(document);
    if (!parsed.success) {
      await quarantine(this.memoryPath);
      return [];
    }
    const entries = parsed.data.entries.flatMap((entry) => {
      const validated = memoryEntrySchema.safeParse(entry);
      return validated.success ? [cloneEntry(validated.data)] : [];
    });
    if (entries.length !== parsed.data.entries.length) {
      await writePrivateBytes(this.dataDir, brokenPath(this.memoryPath), raw);
    }
    return entries;
  }

  async loadState(): Promise<PersistedManagerState> {
    if (this.stateCache) return cloneState(this.stateCache);
    return this.ordered(async () => {
      if (this.stateCache) return cloneState(this.stateCache);
      const loaded = await this.readStateFromDisk();
      this.stateCache = loaded;
      return cloneState(loaded);
    });
  }

  updateState(
    mutator: (draft: PersistedManagerState) => PersistedManagerState | void,
    now: () => string = () => new Date().toISOString(),
  ): Promise<PersistedManagerState> {
    return this.ordered(async () => {
      const current = await this.readStateFromDisk();
      const updated = mutator(current) ?? current;
      updated.updatedAt = now();
      await writePrivateAtomic(this.dataDir, this.statePath, updated);
      this.stateCache = updated;
      return cloneState(updated);
    });
  }

  async loadMemories(): Promise<MemoryEntry[]> {
    if (this.memoryCache) return this.memoryCache.map(cloneEntry);
    return this.ordered(async () => {
      if (this.memoryCache) return this.memoryCache.map(cloneEntry);
      const loaded = await this.readMemoriesFromDisk();
      this.memoryCache = loaded;
      return loaded.map(cloneEntry);
    });
  }

  async memoryCount(): Promise<number> {
    const entries = await this.loadMemories();
    return entries.length;
  }

  remember(
    input: {
      key: string;
      value: string;
      category?: MemoryCategory;
      tags?: readonly string[];
      source?: string;
    },
    now: () => string = () => new Date().toISOString(),
  ): Promise<{ entry: MemoryEntry; totalCount: number; evictedKeys: string[] }> {
    return this.ordered(async () => {
      const key = normalizeMemoryKey(input.key);
      if (!key) {
        throw new Error("Memory key must contain at least one letter or digit.");
      }
      const value = input.value.trim().slice(0, 4000);
      if (!value) {
        throw new Error("Memory value cannot be empty.");
      }
      const category = memoryCategorySchema.parse(input.category ?? "preference");
      const tags = normalizeTags(input.tags ?? []);
      const source = input.source?.trim().slice(0, 120) || undefined;
      const timestamp = now();

      const entries = await this.readMemoriesFromDisk();

      const existingIdx = entries.findIndex((item) => item.key === key);
      const createdAt = existingIdx >= 0 ? entries[existingIdx].createdAt : timestamp;
      const nextEntry: MemoryEntry = {
        key,
        value,
        category,
        tags,
        ...(source ? { source } : {}),
        createdAt,
        updatedAt: timestamp,
      };

      if (existingIdx >= 0) {
        entries.splice(existingIdx, 1);
      }
      entries.unshift(nextEntry);

      const evictedKeys: string[] = [];
      if (entries.length > this.maxMemories) {
        // Keep most recently updated entries.
        entries.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
        while (entries.length > this.maxMemories) {
          const evicted = entries.pop();
          if (evicted) evictedKeys.push(evicted.key);
        }
      }

      const fileData: PersistedMemoryFile = { version: 1, entries };
      await writePrivateAtomic(this.dataDir, this.memoryPath, fileData);
      this.memoryCache = entries;
      this.memoryRevision += 1;
      return {
        entry: cloneEntry(nextEntry),
        totalCount: entries.length,
        evictedKeys,
      };
    });
  }

  async recall(options: {
    query?: string;
    category?: MemoryCategory;
    tags?: readonly string[];
    limit?: number;
  }): Promise<{ matches: MemoryMatch[]; totalCount: number }> {
    const entries = await this.loadMemories();
    const limit = Math.max(1, Math.min(50, options.limit ?? 10));
    const scored: MemoryMatch[] = [];
    for (const entry of entries) {
      const score = scoreMemoryEntry(entry, options);
      if (score > 0) {
        scored.push({ entry, score });
      }
    }
    scored.sort((a, b) => {
      if (b.score !== a.score) return b.score - a.score;
      return b.entry.updatedAt.localeCompare(a.entry.updatedAt);
    });
    return {
      matches: scored.slice(0, limit),
      totalCount: entries.length,
    };
  }

  async listMemories(options: {
    category?: MemoryCategory;
    limit?: number;
  } = {}): Promise<{ entries: MemoryEntry[]; totalCount: number }> {
    const all = await this.loadMemories();
    const filtered = options.category
      ? all.filter((item) => item.category === options.category)
      : all;
    filtered.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
    const limit = Math.max(1, Math.min(200, options.limit ?? 50));
    return {
      entries: filtered.slice(0, limit),
      totalCount: all.length,
    };
  }

  forget(rawKey: string): Promise<{ removed: boolean; key: string; totalCount: number }> {
    return this.ordered(async () => {
      const key = normalizeMemoryKey(rawKey);
      const entries = await this.readMemoriesFromDisk();
      const before = entries.length;
      const next = entries.filter((item) => item.key !== key);
      const removed = next.length !== before;
      if (removed) {
        const fileData: PersistedMemoryFile = { version: 1, entries: next };
        await writePrivateAtomic(this.dataDir, this.memoryPath, fileData);
        this.memoryCache = next;
        this.memoryRevision += 1;
      }
      return {
        removed,
        key,
        totalCount: next.length,
      };
    });
  }

  async buildMemorySummary(
    limit = 12,
    options: { maxTotalChars?: number } = {},
  ): Promise<string[]> {
    const maxTotalChars = options.maxTotalChars ?? MEMORY_SUMMARY_TOTAL_MAX_CHARS;
    if (limit <= 0 || maxTotalChars <= 0) return [];

    const all = await this.loadMemories();
    if (all.length === 0) return [];
    const sorted = [...all].sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));

    const openRequests = sorted.find((item) => item.key === OPEN_REQUESTS_KEY);
    const others = openRequests
      ? sorted.filter((item) => item.key !== OPEN_REQUESTS_KEY)
      : sorted;

    const result: string[] = [];
    let usedChars = 0;

    if (openRequests) {
      const header = formatMemoryHeader(openRequests);
      const entry = formatOpenRequestsEntry(header, openRequests.value, maxTotalChars);
      result.push(entry);
      usedChars = entry.length;
    }

    for (const item of others) {
      if (result.length >= limit) break;
      const header = formatMemoryHeader(item);
      const compactValue = sanitizeInline(item.value);
      const value = truncateValue(compactValue, MEMORY_SUMMARY_NOTE_MAX_CHARS);
      const entry = `${header} ${value}`;
      const separator = result.length > 0 ? 1 : 0;
      if (usedChars + separator + entry.length > maxTotalChars) {
        break;
      }
      result.push(entry);
      usedChars += separator + entry.length;
    }

    return result;
  }
}

function formatSummaryTimestamp(raw: string): string {
  const trimmed = sanitizeInline(raw);
  if (!trimmed) return "";
  const ms = Date.parse(trimmed);
  if (Number.isNaN(ms)) return trimmed;
  return `${new Date(ms).toISOString().slice(0, 16).replace("T", " ")}Z`;
}

function formatMemoryHeader(item: MemoryEntry): string {
  const safeCategory = sanitizeInline(item.category);
  const safeKey = sanitizeInline(item.key);
  const safeTags = item.tags.map(sanitizeInline).filter(Boolean);
  const tagText = safeTags.length > 0 ? ` [${safeTags.join(", ")}]` : "";
  const updated = formatSummaryTimestamp(item.updatedAt);
  const created = formatSummaryTimestamp(item.createdAt);
  const metaParts: string[] = [];
  if (updated) metaParts.push(`updated ${updated}`);
  if (created && created !== updated) metaParts.push(`created ${created}`);
  const metaText = metaParts.length > 0 ? ` (${metaParts.join(", ")})` : "";
  return `- (${safeCategory}) ${safeKey}${tagText}${metaText}:`;
}
