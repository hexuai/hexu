import { expect, test } from "bun:test";
import { ApprovalPause } from "./approval-pause";

test("pauses until all approvals and questions resolve", () => {
  const pause = new ApprovalPause();
  expect(pause.paused).toBe(false);
  pause.request("a", "approval");
  pause.request("a", "question");
  pause.request("b", "approval");
  expect(pause.paused).toBe(true);
  pause.resolve("a", "question");
  pause.resolve("a", "approval");
  expect(pause.paused).toBe(true);
  pause.resolve("a", "approval");
  expect(pause.paused).toBe(true);
  pause.resolve("b", "approval");
  expect(pause.paused).toBe(false);
});

test("duplicate delivery and agent close do not leave a stale pause", () => {
  const pause = new ApprovalPause();
  pause.request("a", "approval");
  pause.request("a", "approval");
  pause.resolve("a", "approval");
  expect(pause.paused).toBe(false);
  pause.request("a", "question");
  pause.clear("a");
  expect(pause.paused).toBe(false);
});

test("input queued before a pause cannot replay after resume", () => {
  const pause = new ApprovalPause();
  const epoch = pause.inputEpoch()!;
  expect(pause.canSend(epoch)).toBe(true);
  pause.request("a", "approval");
  expect(pause.inputEpoch()).toBeNull();
  pause.resolve("a", "approval");
  expect(pause.canSend(epoch)).toBe(false);
  expect(pause.canSend(pause.inputEpoch()!)).toBe(true);
});
