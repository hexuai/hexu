import { expect, test } from "bun:test";
import { classifyRisk } from "./risk";

test.each(["shell", "write", "edit"])("flags %s tools as elevated", (type) => {
  expect(classifyRisk({ kind: "tool", detail: { type } })?.risk).toBe("elevated");
});

test.each(["read", "search"])("marks %s tools for review", (type) => {
  expect(classifyRisk({ kind: "tool", detail: { type } })?.risk).toBe("review");
});

test("classifies plans and mode changes separately from questions", () => {
  expect(classifyRisk({ kind: "plan" })?.risk).toBe("review");
  expect(classifyRisk({ kind: "mode" })?.risk).toBe("elevated");
  expect(classifyRisk({ kind: "question" })).toBeNull();
});

test("keeps unknown, missing, and external tool effects unknown", () => {
  expect(classifyRisk({ kind: "tool", detail: { type: "future" } })?.risk).toBe("unknown");
  expect(classifyRisk({ kind: "tool" })?.risk).toBe("unknown");
  expect(classifyRisk({})?.risk).toBe("unknown");
  expect(classifyRisk({ kind: "tool", detail: { type: "read" }, mcp: {} })?.risk).toBe("unknown");
});
