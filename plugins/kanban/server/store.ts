import { randomUUID } from "node:crypto";
import { mkdirSync, openSync, closeSync, fsyncSync, readFileSync, renameSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Card } from "../shared/model";

interface Board { version: 1; revision: number; cards: Card[] }

export class BoardStore {
  constructor(private dir: string) {}

  read(workspaceId: string): Board {
    try {
      const board: Board = JSON.parse(readFileSync(join(this.dir, workspaceId + ".json"), "utf8"));
      if (board.version !== 1 || !Number.isSafeInteger(board.revision) || !Array.isArray(board.cards)) {
        throw new Error("Unsupported board format.");
      }
      return board;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
      return { version: 1, revision: 0, cards: [] };
    }
  }

  change(workspaceId: string, apply: (board: Board) => Card) {
    mkdirSync(this.dir, { recursive: true, mode: 0o700 });
    const path = join(this.dir, workspaceId + ".json");
    const lock = path + ".lock";
    let fd: number;
    try {
      fd = openSync(lock, "wx", 0o600);
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error;
      throw new Error("Board writer lock is held. Retry after refreshing.");
    }
    const temporary = path + "." + randomUUID() + ".tmp";
    try {
      const board = this.read(workspaceId);
      const card = apply(board);
      board.revision++;
      const output = openSync(temporary, "wx", 0o600);
      try {
        writeFileSync(output, JSON.stringify(board) + "\n");
        fsyncSync(output);
      } finally {
        closeSync(output);
      }
      renameSync(temporary, path);
      if (process.platform !== "win32") {
        const directory = openSync(this.dir, "r");
        try { fsyncSync(directory); } finally { closeSync(directory); }
      }
      return { card, revision: board.revision };
    } finally {
      try { unlinkSync(temporary); } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
      } finally {
        closeSync(fd);
        unlinkSync(lock);
      }
    }
  }
}
