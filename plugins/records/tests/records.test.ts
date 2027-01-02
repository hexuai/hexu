import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { RecordStore } from "../server/store";

test("records preserve IDs, enforce decision and planning guards, and detect external edits", () => {
  const dir = mkdtempSync(join(tmpdir(), "records-test-"));
  const db = new RecordStore(dir, join(dir, "data"));
  const decision = "## Decision\n\nUse a shared queue.\n\n## Consequences\n\nOwners coordinate migrations.";
  try {
    expect(() => db.create("adrs", "Missing", "missing", "## Context\n\nExample")).toThrow("Consequences");
    expect(() => db.create("adrs", "Fenced", "fenced", "```md\n## Consequences\nFake\n```")).toThrow("Consequences");
    const original = db.create("adrs", "Queue", "queue", decision);
    const replacement = db.create("adrs", "New Queue", "new-queue", decision);
    expect(() => db.edit("adrs", 1, original.revision, { status: "superseded" })).toThrow("replacement");
    expect(() => db.edit("adrs", 1, original.revision, { status: "superseded", replacement: 1 })).toThrow("different");
    const retired = db.edit("adrs", 1, original.revision, { status: "superseded", replacement: 2 });
    expect(retired.markdown).toContain("Superseded by ADR 2.");
    expect(() => db.edit("adrs", 1, original.revision, { slug: "old" })).toThrow("changed");
    const renamed = db.edit("adrs", 2, replacement.revision, { slug: "new-worker-queue" });
    expect(renamed.id).toBe(2);
    const index = readFileSync(join(dir, "docs/adrs/README.md"), "utf8");
    expect(index).toContain("(0002-new-worker-queue.md)");
    expect(index).not.toContain("(0002-new-queue.md)");
    const path = join(dir, "docs/adrs", renamed.file);
    writeFileSync(path, renamed.markdown + "\nExternal edit.\n");
    expect(() => db.edit("adrs", 2, renamed.revision, { body: decision })).toThrow("changed");

    const draft = db.create("prds", "Queue frontend", "queue-frontend", "## Problem\n\nFind the queue.");
    expect(draft.missing).toContain("Acceptance criteria");
    expect(() => db.edit("prds", 1, draft.revision, { status: "planned" })).toThrow("PRD needs");
    const complete = db.edit("prds", 1, draft.revision, {
      body: "## Problem\n\nFind the queue.\n\n" + draft.missing.map((part) =>
        "## " + part + "\n\n" + (part === "Acceptance criteria" ? "- [ ] Open the queue." : "Reviewed.")).join("\n\n"),
    });
    expect(db.edit("prds", 1, complete.revision, { status: "planned" }).status).toBe("planned");
    db.create("rfcs", "Queue RFC", "queue-rfc", "Queue design");
    db.create("reports", "Queue runbook", "queue-runbook", "Queue triage");
    expect(db.list("queue").filter((group) => group.groups.length)).toHaveLength(4);
    expect(db.list()[0].nextNumber).toBe(3);
    mkdirSync(join(dir, "docs/reports/runbooks"));
    writeFileSync(join(dir, "docs/reports/runbooks/0040-recover.md"), "# Restore worker queue\n\n## Status\n\nopen\n");
    writeFileSync(join(dir, "docs/reports/runbooks/README.md"), "# Runbooks\n\n- [Restore](./0040-recover.md)\n");
    const nested = db.open("reports", "runbooks/0040-recover.md");
    expect(nested.id).toBe(40);
    expect(db.edit("reports", nested.file, nested.revision, { slug: "restore-queue" }).file).toBe("runbooks/0040-restore-queue.md");
    expect(readFileSync(join(dir, "docs/reports/runbooks/README.md"), "utf8")).toContain("(./0040-restore-queue.md)");
    expect(db.list("restore worker queue")[3].groups[0].records[0].id).toBe(40);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("workspace directories and record links cannot redirect the store", () => {
  if (process.platform === "win32") return;
  const dir = mkdtempSync(join(tmpdir(), "records-links-"));
  try {
    mkdirSync(join(dir, "outside"));
    symlinkSync(join(dir, "outside"), join(dir, "docs"));
    const db = new RecordStore(dir, join(dir, "data"));
    expect(() => db.create("reports", "Title", "title", "")).toThrow("directory");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
