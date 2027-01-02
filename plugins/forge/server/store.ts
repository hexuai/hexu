import { createHash, randomUUID } from "node:crypto";
import { readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";

interface ReviewState {
  revision: string;
  viewed: string[];
  session: string | null;
}

export interface StoreSummary {
  trackedCount: number;
  viewedFileCount: number;
  linkedSessionCount: number;
  unreadableCount: number;
  truncated: boolean;
}

const RECORD_FILE_RE = /^[a-f0-9]{64}\.json$/;
const MAX_SUMMARY_FILES = 500;
const MAX_RECORD_BYTES = 1024 * 1024;

export class Store {
  constructor(private readonly directory: string) {}

  private path(key: string) {
    return join(this.directory, createHash("sha256").update(key).digest("hex") + ".json");
  }

  read(key: string, revision: string): ReviewState {
    let previous: ReviewState;
    try {
      previous = JSON.parse(readFileSync(this.path(key), "utf8"));
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
      return { revision, viewed: [], session: null };
    }
    return {
      revision,
      viewed: previous.revision === revision ? previous.viewed : [],
      session: previous.session,
    };
  }

  update(key: string, state: ReviewState) {
    const path = this.path(key);
    const temporary = path + "." + randomUUID();
    try {
      writeFileSync(temporary, JSON.stringify(state), { mode: 0o600, flag: "wx" });
      renameSync(temporary, path);
    } finally {
      rmSync(temporary, { force: true });
    }
  }

  summarize(): StoreSummary {
    let entries: string[];
    try {
      entries = readdirSync(this.directory).filter((name) => RECORD_FILE_RE.test(name)).sort();
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") {
        return {
          trackedCount: 0,
          viewedFileCount: 0,
          linkedSessionCount: 0,
          unreadableCount: 0,
          truncated: false,
        };
      }
      throw error;
    }

    const truncated = entries.length > MAX_SUMMARY_FILES;
    let trackedCount = 0;
    let viewedFileCount = 0;
    let linkedSessionCount = 0;
    let unreadableCount = 0;

    for (const name of entries.slice(0, MAX_SUMMARY_FILES)) {
      const filePath = join(this.directory, name);
      try {
        const stats = statSync(filePath);
        if (!stats.isFile() || stats.size > MAX_RECORD_BYTES) {
          unreadableCount += 1;
          continue;
        }
        const parsed = JSON.parse(readFileSync(filePath, "utf8")) as unknown;
        if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
          unreadableCount += 1;
          continue;
        }
        const record = parsed as Record<string, unknown>;
        trackedCount += 1;
        if (Array.isArray(record.viewed)) {
          viewedFileCount += record.viewed.filter((entry) => typeof entry === "string").length;
        }
        if (typeof record.session === "string" && record.session.trim().length > 0) {
          linkedSessionCount += 1;
        }
      } catch {
        unreadableCount += 1;
      }
    }

    return {
      trackedCount,
      viewedFileCount,
      linkedSessionCount,
      unreadableCount,
      truncated,
    };
  }
}
