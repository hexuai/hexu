import { createHash, randomUUID } from "node:crypto";
import { readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

interface ReviewState {
  revision: string;
  viewed: string[];
  session: string | null;
}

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
}
