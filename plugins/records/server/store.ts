import { createHash, randomUUID } from "node:crypto";
import {
  closeSync, fsyncSync, lstatSync, mkdirSync, openSync, readFileSync,
  readdirSync, realpathSync, renameSync, unlinkSync, writeFileSync,
} from "node:fs";
import { join, posix } from "node:path";
import { recordPath, statuses, stores, type Entry, type Store } from "../shared/model";

const digest = (value: string) => createHash("sha256").update(value).digest("hex");
const missingFile = (error: unknown) => (error as NodeJS.ErrnoException).code === "ENOENT";
const directoryName = /^[a-zA-Z0-9][a-zA-Z0-9_.-]*$/;
const numbered = /^(\d{4,})-[a-zA-Z]/;

function read(path: string): string | null {
  try {
    if (!lstatSync(path).isFile()) throw new Error("Expected a regular Markdown file.");
    return readFileSync(path, "utf8");
  } catch (error) {
    if (missingFile(error)) return null;
    throw error;
  }
}

function ensureDirectory(path: string, create: boolean) {
  try {
    if (!lstatSync(path).isDirectory()) throw new Error("Expected a real records directory.");
  } catch (error) {
    if (!missingFile(error)) throw error;
    if (!create) return false;
    mkdirSync(path);
  }
  return true;
}

function write(path: string, contents: string) {
  const temp = path + "." + randomUUID() + ".tmp";
  const fd = openSync(temp, "wx", 0o600);
  try {
    try {
      writeFileSync(fd, contents);
      fsyncSync(fd);
    } finally {
      closeSync(fd);
    }
    renameSync(temp, path);
  } finally {
    try { unlinkSync(temp); } catch (error) {
      if (!missingFile(error)) throw error;
    }
  }
}

function sections(markdown: string) {
  const lines = markdown.replace(/\r\n/g, "\n").split("\n");
  const headings: { name: string; line: number }[] = [];
  let fence = "";
  for (let line = 0; line < lines.length; line++) {
    const marker = /^ {0,3}(`{3,}|~{3,})(.*)$/.exec(lines[line]);
    if (marker) {
      if (!fence) fence = marker[1];
      else if (marker[1].startsWith(fence) && !marker[2].trim()) fence = "";
      continue;
    }
    if (fence) continue;
    const heading = /^ {0,3}##\s+(.+?)\s*#*\s*$/.exec(lines[line]);
    if (heading) headings.push({ name: heading[1].toLowerCase(), line });
  }
  return headings.map((heading, index) => {
    const end = headings[index + 1]?.line ?? lines.length;
    return { ...heading, end, body: lines.slice(heading.line + 1, end).join("\n").trim() };
  });
}

const prdSections = ["Problem", "Goals", "Non-goals", "Dependencies", "Implementation", "Failure modes", "Acceptance criteria"];
export function checklist(markdown: string) {
  const parsed = sections(markdown);
  return prdSections.filter((name) => {
    const body = parsed.find((section) => section.name === name.toLowerCase())?.body ?? "";
    const content = body.replace(/<!--[\s\S]*?-->/g, "").trim();
    if (name === "Acceptance criteria") return !/^\s*- \[[ xX]\]\s+\S/m.test(content);
    return !content;
  });
}

function entry(store: Store, file: string, markdown: string): Entry {
  const body = sections(markdown).find((section) => section.name === "status")?.body ?? "";
  const normalized = body.split("\n")[0].replace(/[*_`]/g, "").toLowerCase();
  const status = statuses[store].find((value) =>
    normalized === value || [" ", ".", ":", "("].some((suffix) => normalized.startsWith(value + suffix)));
  const number = numbered.exec(posix.basename(file))?.[1];
  return {
    store, file, markdown, id: number ? Number(number) : null,
    title: /^#\s+(.+)$/m.exec(markdown)?.[1].trim() ?? file,
    status: status ?? (normalized || "unknown"),
    revision: digest(file + "\0" + markdown),
    missing: store === "prds" ? checklist(markdown) : [],
  };
}

function validateBody(body: string, store: Store) {
  const parts = sections(body);
  if (parts.some((part) => part.name === "status")) throw new Error("Use the status action to change status.");
  if (store === "adrs" && !parts.some((part) => part.name === "consequences" && part.body.replace(/<!--[\s\S]*?-->/g, "").trim())) {
    throw new Error("ADRs require a nonempty Consequences section.");
  }
}

interface Change { file: string; before: string | null; after: string | null }
interface Journal { store: Store; changes: Change[] }

export class RecordStore {
  private root: string;
  private key: string;

  constructor(cwd: string, private dataDir: string) {
    this.root = realpathSync(cwd);
    this.key = join(dataDir, digest(this.root));
  }

  private dir(store: Store, create = false) {
    const docs = join(this.root, "docs");
    const path = join(docs, store);
    return ensureDirectory(docs, create) && ensureDirectory(path, create) ? path : null;
  }

  private safePath(directory: string, file: string) {
    if (!recordPath.test(file)) throw new Error("Invalid record path.");
    const parts = file.split("/");
    const name = parts.pop()!;
    for (const part of parts) {
      directory = join(directory, part);
      if (!ensureDirectory(directory, false)) throw new Error("Record directory is missing.");
    }
    return join(directory, name);
  }

  private readEntries(store: Store) {
    const path = this.dir(store);
    if (!path) return [];
    const entries: Entry[] = [];
    function scan(directory: string, prefix: string) {
      for (const item of readdirSync(directory, { withFileTypes: true })) {
        const file = prefix + item.name;
        const absolute = join(directory, item.name);
        if (item.isDirectory() && directoryName.test(item.name)) {
          scan(absolute, file + "/");
        } else if (item.isFile() && recordPath.test(file) && !/^(README|TEMPLATE|INDEX)\.md$/i.test(item.name)) {
          const markdown = read(absolute);
          if (markdown !== null) entries.push(entry(store, file, markdown));
        }
      }
    }
    scan(path, "");
    return entries.sort((a, b) => (a.id ?? Infinity) - (b.id ?? Infinity) || a.file.localeCompare(b.file));
  }

  private next(entries: Entry[]) {
    return entries.reduce((max, item) => Math.max(max, item.id ?? 0), 0) + 1;
  }

  private withLock<T>(run: () => T): T {
    mkdirSync(this.dataDir, { recursive: true, mode: 0o700 });
    const lock = this.key + ".lock";
    let fd: number;
    try { fd = openSync(lock, "wx", 0o600); } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "EEXIST") throw error;
      throw new Error("Records writer lock is held. Retry after refreshing.");
    }
    try {
      this.recover();
      return run();
    } finally {
      closeSync(fd);
      unlinkSync(lock);
    }
  }

  private recover() {
    const pending = this.key + ".json";
    const raw = read(pending);
    if (raw === null) return;
    const journal: Journal = JSON.parse(raw);
    if (!stores.includes(journal.store)) throw new Error("Invalid records journal.");
    const directory = this.dir(journal.store);
    if (!directory) throw new Error("Records directory for pending transaction is missing.");
    for (const change of journal.changes) {
      const current = read(this.safePath(directory, change.file));
      if (current !== change.before && current !== change.after) {
        throw new Error("Pending records transaction conflicts with an external edit.");
      }
    }
    for (const change of journal.changes) {
      const path = this.safePath(directory, change.file);
      const current = read(path);
      if (current === change.after) continue;
      if (current !== change.before) throw new Error("Record changed outside the plugin.");
      if (change.after === null) unlinkSync(path);
      else write(path, change.after);
    }
    unlinkSync(pending);
  }

  private commit(store: Store, changes: Change[]) {
    const directory = this.dir(store, true)!;
    for (const change of changes) {
      if (read(this.safePath(directory, change.file)) !== change.before) throw new Error("Record changed outside the plugin.");
    }
    write(this.key + ".json", JSON.stringify({ store, changes }));
    this.recover();
  }

  list(query = "") {
    return this.withLock(() => stores.map((store) => {
      const entries = this.readEntries(store);
      const groups: { status: string; records: Entry[] }[] = [];
      for (const record of entries) {
        if (query && !(record.file + "\n" + record.markdown).toLowerCase().includes(query.toLowerCase())) continue;
        let group = groups.find((item) => item.status === record.status);
        if (!group) {
          group = { status: record.status, records: [] };
          groups.push(group);
        }
        group.records.push(record);
      }
      return { store, nextNumber: this.next(entries), groups: groups.map(({ status, records }) => ({
        status, records: records.map(({ markdown, ...summary }) => summary),
      })) };
    }));
  }

  private find(entries: Entry[], selector: number | string) {
    const matches = entries.filter((item) => typeof selector === "number" ? item.id === selector : item.file === selector);
    if (matches.length !== 1) throw new Error(matches.length ? "Duplicate number. Select by filename." : "Record not found.");
    return matches[0];
  }

  open(store: Store, selector: number | string) {
    return this.withLock(() => this.find(this.readEntries(store), selector));
  }

  create(store: Store, title: string, slug: string, body: string) {
    return this.withLock(() => {
      validateBody(body, store);
      const id = this.next(this.readEntries(store));
      const file = String(id).padStart(4, "0") + "-" + slug + ".md";
      const markdown = "# " + title + "\n\n## Status\n\n" + statuses[store][0] + "\n\n" + body.trim() + "\n";
      const changes = [{ file, before: null, after: markdown }, ...this.indexChanges(store, file, title)];
      this.commit(store, changes);
      return entry(store, file, markdown);
    });
  }

  private indexChanges(store: Store, file: string, title: string, oldFile?: string): Change[] {
    const directory = this.dir(store);
    const parent = posix.dirname(file);
    const indexPaths = parent === "." ? ["README.md", "INDEX.md"] : [
      "README.md", "INDEX.md", parent + "/README.md", parent + "/INDEX.md",
    ];
    const changes: Change[] = [];
    for (const path of indexPaths) {
      const before = directory ? read(this.safePath(directory, path)) : null;
      if (before === null || !oldFile) continue;
      const relativeOld = posix.relative(posix.dirname(path), oldFile);
      const relativeNew = posix.relative(posix.dirname(path), file);
      const after = before.replace(/(\]\(<?(?:\.\/)?)([^\s)#>]+)(?=[\s)#>])/g,
        (whole, prefix: string, target: string) => target === relativeOld ? prefix + relativeNew : whole);
      if (after !== before) changes.push({ file: path, before, after });
    }
    if (changes.length) return changes;
    const path = "README.md";
    const before = directory ? read(this.safePath(directory, path)) : null;
    const index = before ?? "# " + store.toUpperCase() + "\n";
    const label = title.replace(/[\\\[\]]/g, "\\$&");
    return [{ file: path, before, after: index.trimEnd() + "\n\n- [" + label + "](" + file + ")\n" }];
  }

  edit(store: Store, selector: number | string, revision: string,
    action: { body: string } | { status: string; replacement?: number } | { slug: string }) {
    return this.withLock(() => {
      const entries = this.readEntries(store);
      const current = this.find(entries, selector);
      if (current.revision !== revision) throw new Error("Record changed. Reopen before retrying.");
      let markdown = current.markdown;
      let file = current.file;
      const changes: Change[] = [];
      if ("body" in action) {
        validateBody(action.body, store);
        const section = sections(markdown).find((item) => item.name === "status");
        const statusBody = section?.body || current.status;
        markdown = "# " + current.title + "\n\n## Status\n\n" + statusBody + "\n\n" + action.body.trim() + "\n";
      } else if ("slug" in action) {
        if (current.id === null) throw new Error("Only numbered records can be renamed.");
        const basename = posix.basename(current.file);
        file = posix.join(posix.dirname(current.file), basename.slice(0, basename.indexOf("-")) + "-" + action.slug + ".md");
        if (file === current.file) return current;
        changes.push({ file, before: null, after: markdown });
        changes.push(...this.indexChanges(store, file, current.title, current.file));
      } else {
        if (!statuses[store].includes(action.status)) throw new Error("Invalid status for this store.");
        let replacement = "";
        if (store === "adrs" && action.status === "superseded") {
          if (action.replacement === undefined) throw new Error("Specify the replacement ADR number.");
          const next = this.find(entries, action.replacement);
          if (next.file === current.file || next.status === "superseded") throw new Error("Choose a different, current replacement ADR.");
          replacement = "\n\nSuperseded by ADR " + next.id + ".";
        }
        if (store === "prds" && action.status === "planned" && current.missing.length) {
          throw new Error("PRD needs: " + current.missing.join(", "));
        }
        const lines = markdown.replace(/\r\n/g, "\n").split("\n");
        const part = sections(markdown).find((item) => item.name === "status");
        const block = ["## Status", "", action.status + replacement, ""];
        if (part) {
          const statusLine = lines.findIndex((line, index) => index > part.line && index < part.end && !!line.trim());
          const previousReplacement = lines.findIndex((line, index) =>
            index > statusLine && index < part.end && /^Superseded by ADR \d+\.$/.test(line));
          if (previousReplacement !== -1) lines.splice(previousReplacement, 1);
          if (statusLine === -1) lines.splice(part.line + 1, 0, "", action.status + replacement);
          else lines[statusLine] = action.status + replacement;
        } else {
          lines.splice(/^#\s/.test(lines[0]) ? 1 : 0, 0, "", ...block);
        }
        markdown = lines.join("\n").trimEnd() + "\n";
      }
      changes.push({ file: current.file, before: current.markdown, after: file === current.file ? markdown : null });
      this.commit(store, changes);
      return entry(store, file, markdown);
    });
  }
}
