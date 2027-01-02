import { expect, test } from "bun:test";
import { LoopGuard, reviewTurn } from "./turn-review";

const call = (id: number, input: unknown, status = "failed") => ({
  callId: String(id), name: "lookup", status, detail: { type: "unknown", input },
});

test("canonicalizes inputs, ignores duplicate results and rearms after success", () => {
  const guard = new LoopGuard();
  const a = { query: "a", options: { limit: 1, exact: true } };
  const b = { options: { exact: true, limit: 1 }, query: "a" };
  expect(guard.observe(call(1, a), 3)).toBeNull();
  expect(guard.observe(call(1, a), 3)).toBeNull();
  expect(guard.observe(call(2, b), 3)).toBeNull();
  expect(guard.observe(call(3, a), 3)).toContain("same tool call failed 3 times");
  expect(guard.observe(call(4, a), 3)).toBeNull();
  expect(guard.observe(call(5, a, "completed"), 3)).toBeNull();
  expect(guard.observe(call(6, a), 3)).toBeNull();
  expect(guard.observe(call(7, b), 3)).toBeNull();
  expect(guard.observe(call(8, a), 3)).toContain("same tool call");
});

test("detects alternating failures without comparing result data", () => {
  const guard = new LoopGuard();
  const shell = (id: number, command: string) => ({
    ...call(id, null, "completed"), detail: { type: "shell", command, output: String(id), exitCode: 1 },
  });
  expect(guard.observe(shell(1, "check a"), 4)).toBeNull();
  expect(guard.observe(shell(2, "check b"), 4)).toBeNull();
  expect(guard.observe(shell(3, "check a"), 4)).toBeNull();
  expect(guard.observe(shell(4, "check b"), 4)).toContain("alternated");
  expect(guard.observe(shell(5, "check a"), 4)).toBeNull();
});

test("advises only for failed verification or edits without a later check", () => {
  const edit = { ...call(1, null, "completed"), detail: { type: "edit", filePath: "code.ts" } };
  const verify = {
    ...call(2, null, "completed"), detail: { type: "shell", command: "bun test", exitCode: 0 },
  };
  expect(reviewTurn([verify])).toBeNull();
  expect(reviewTurn([verify, edit])).toContain("after the last edit");
  expect(reviewTurn([edit, verify])).toBeNull();
  expect(reviewTurn([edit, { ...verify, status: "failed" }])).toContain("failed");
  const conflict = {
    ...edit, detail: { ...edit.detail, newString: "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> branch\n" },
  };
  expect(reviewTurn([conflict])).toContain("conflict markers");
  const resolved = { ...edit, detail: { ...edit.detail, type: "write", content: "a" } };
  expect(reviewTurn([conflict, resolved, verify])).toBeNull();
});
