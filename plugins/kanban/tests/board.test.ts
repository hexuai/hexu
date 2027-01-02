import { expect, test } from "bun:test";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import contribute from "../index.server";
import { BoardStore } from "../server/store";

test("concurrent claims conflict and later updates retain work, dependencies and cost", async () => {
  const dir = mkdtempSync(join(tmpdir(), "kanban-test-"));
  const methods = new Map<string, (args: Record<string, unknown>, context: unknown) => Promise<any>>();
  const paseo = { workspaces: { ref: (id: string) => ({ refresh: async () => ({ id }) }) } };
  contribute({
    dataDir: dir,
    handle: (contract: { name: string }, run: (args: Record<string, unknown>, context: unknown) => Promise<unknown>) =>
      methods.set(contract.name, run),
    addHook: () => () => {},
  } as unknown as PluginServerContext);
  const rpc = (method: string, input: Record<string, unknown> = {}, workspaceId = "one") =>
    methods.get("kanban_" + method)!({ workspaceId, ...input }, { paseo });
  try {
    let { card } = await rpc("add", { title: "First" });
    const other = (await rpc("add", { title: "Second" })).card;
    const claims = await Promise.allSettled([
      rpc("claim", { id: card.id, revision: card.revision, actor: "alpha" }),
      rpc("claim", { id: card.id, revision: card.revision, actor: "beta" }),
    ]);
    expect(claims.map((claim) => claim.status).sort()).toEqual(["fulfilled", "rejected"]);
    card = (await rpc("list", { status: "in_progress", assignee: "alpha" })).cards[0] ??
      (await rpc("list", { status: "in_progress", assignee: "beta" })).cards[0];
    const edit = (method: string, input: Record<string, unknown>) =>
      rpc(method, { id: card.id, revision: card.revision, actor: card.assignee, ...input });
    await expect(rpc("claim", { id: card.id, revision: card.revision, actor: "another" })).rejects.toThrow("already claimed");
    card = (await edit("depend", { dependency: other.id })).card;
    await expect(rpc("depend", { id: other.id, revision: other.revision, dependency: card.id })).rejects.toThrow("cycle");
    await expect(rpc("delete", { id: other.id, revision: other.revision, confirm: true })).rejects.toThrow("dependencies");
    card = (await edit("subtask", { task: "Verify" })).card;
    card = (await edit("subtask", { index: 0, done: true })).card;
    card = (await edit("cost", { key: "entry", tokens: 500, micros: 42 })).card;
    await expect(edit("cost", { key: "entry", tokens: 500, micros: 42 })).rejects.toThrow("already recorded");
    card = (await edit("log", { text: "Verified" })).card;
    expect((await rpc("list")).total).toEqual({ tokens: 500, micros: 42 });
    expect((await rpc("list", {}, "two")).cards).toEqual([]);
    const persisted = new BoardStore(dir).read("one").cards.find((item) => item.id === card.id);
    expect(persisted?.subtasks[0].done).toBe(true);
    expect(persisted?.log[0].text).toBe("Verified");

    writeFileSync(join(dir, "one.json.lock"), "");
    await expect(edit("update", { title: "Blocked write" })).rejects.toThrow("lock");
    expect((await rpc("list")).cards[0].title).toBe("First");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
