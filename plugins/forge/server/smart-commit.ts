import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, lstatSync, readlinkSync } from "node:fs";
import { join } from "node:path";
import { promisify } from "node:util";

const exec = promisify(execFile);

async function git(cwd: string, ...args: string[]) {
  return (await exec("git", ["--literal-pathspecs", "-c", "core.quotePath=false", ...args], {
    cwd, encoding: "utf8", timeout: 30_000, maxBuffer: 8 * 1024 * 1024,
  })).stdout;
}

const lines = (text: string) => text.split("\0").filter(Boolean);
const conventional = /^(feat|fix|docs|style|refactor|perf|test|build|ci|chore|revert)(\([\w./-]+\))?!?: \S[^\r\n]*$/;

export interface Group {
  id: string;
  message: string;
  paths: string[];
}
interface Change {
  paths: string[];
  added: boolean;
}

function groupChanges(changes: Change[]): Group[] {
  const groups = new Map<string, { paths: string[]; types: Set<string> }>();
  for (const change of changes) {
    const path = change.paths[0];
    const parts = path.split("/");
    const filename = parts.pop() ?? path;
    const stem = filename.replace(/\.(?:test|spec)\.[^.]+$/, "").replace(/\.[^.]+$/, "");
    const packages = ["apps", "packages", "plugins", "crates", "modules", "libs"];
    const project = packages.includes(parts[0]) && parts.length > 1 ? parts[1] : "";
    const scope = project || ((parts[0] === "src" || parts[0] === "tests") ? parts[1] || stem : parts[0] || stem);
    const key = (scope.toLowerCase().replace(/[^a-z0-9_-]+/g, "-").replace(/^-+|-+$/g, "") || "workspace").slice(0, 48);
    const group = groups.get(key) ?? { paths: [], types: new Set<string>() };
    group.paths.push(...change.paths);
    const type = /\.(md|rst|adoc)$/i.test(path) ? "docs"
      : /(?:^|\/)(?:test|tests|spec)(?:\/|$)|\.(test|spec)\./.test(path) ? "test"
      : path.startsWith(".github/") ? "ci"
      : change.added ? "feat" : "chore";
    group.types.add(type);
    groups.set(key, group);
  }
  return Array.from(groups, ([id, { paths, types }]) => {
    const type = types.has("feat") ? "feat" : types.size === 1 ? [...types][0] : "chore";
    const action = type === "docs" ? "update documentation" : type === "test" ? "update coverage"
      : type === "ci" ? "update automation" : type === "feat" ? "add implementation" : "update files";
    return { id, message: type + "(" + id + "): " + action, paths: [...new Set(paths)].sort() };
  });
}

export class SmartCommit {
  private applying = new Set<string>();

  async plan(cwd: string) {
    const root = (await git(cwd, "rev-parse", "--show-toplevel")).trim();
    const head = (await git(root, "rev-parse", "--verify", "HEAD")).trim();
    for (const operation of ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-apply", "rebase-merge", "sequencer"]) {
      const path = (await git(root, "rev-parse", "--path-format=absolute", "--git-path", operation)).trim();
      if (existsSync(path)) throw new Error("Finish the current Git operation before planning commits.");
    }
    const status = await git(root, "status", "--porcelain=v1", "-z", "--untracked-files=all",
      "--renames", "--ignore-submodules=all");
    const diff = await git(root, "diff", "HEAD", "--binary", "--no-ext-diff", "--no-textconv", "--ignore-submodules=all");
    const staged = await git(root, "diff", "--cached", "--binary", "--no-ext-diff", "--no-textconv", "--ignore-submodules=all");
    const changed = new Set(lines(await git(root, "diff", "HEAD", "--name-only", "-z", "--no-renames", "--ignore-submodules=all")));
    const digest = createHash("sha256").update(JSON.stringify([root, head, status, diff, staged]));
    const changes: Change[] = [];
    const untracked = new Set<string>();
    const records = lines(status);
    if (records.length > 500) throw new Error("Smart Commit supports up to 500 changed paths.");
    for (let index = 0; index < records.length; index++) {
      const record = records[index];
      const code = record.slice(0, 2);
      const path = record.slice(3);
      if (/^(DD|AU|UD|UA|DU|AA|UU)$/.test(code)) throw new Error("Resolve Git conflicts before planning commits.");
      if (path.includes("\uFFFD")) throw new Error("Smart Commit requires valid UTF-8 Git paths.");
      const paths = [path];
      if (code.includes("R") || code.includes("C")) {
        const source = records[++index];
        if (!source || source.includes("\uFFFD")) throw new Error("Rename source is unavailable.");
        if (code.includes("R")) paths.push(source);
      }
      if (code === "??") {
        const file = join(root, path);
        const stat = lstatSync(file);
        if (!stat.isFile() && !stat.isSymbolicLink()) continue;
        const content = stat.isSymbolicLink() ? readlinkSync(file, { encoding: "buffer" })
          : await git(root, "hash-object", "--no-filters", "--", path);
        digest.update(JSON.stringify([path, stat.mode])).update(content);
        untracked.add(path);
      } else if (!paths.some((entry) => changed.has(entry))) {
        continue;
      }
      changes.push({ paths, added: code === "??" || code.includes("A") });
    }
    return { root, head, revision: digest.digest("hex"), groups: groupChanges(changes), untracked };
  }

  async apply(cwd: string, revision: string, id: string, message?: string) {
    const root = (await git(cwd, "rev-parse", "--show-toplevel")).trim();
    if (this.applying.has(root)) throw new Error("A Smart Commit is already running.");
    this.applying.add(root);
    try {
      const plan = await this.plan(root);
      if (plan.revision !== revision) throw new Error("Workspace changed. Refresh the Smart Commit plan.");
      const group = plan.groups.find((group) => group.id === id);
      if (!group) throw new Error("Commit group unavailable.");
      const subject = message ?? group.message;
      if (!conventional.test(subject)) throw new Error("Use a Conventional Commit subject.");
      const newPaths = group.paths.filter((path) => plan.untracked.has(path));
      if (newPaths.length) await git(root, "add", "--intent-to-add", "--", ...newPaths);
      try {
        await git(root, "commit", "--only", "-m", subject, "--", ...group.paths);
      } catch (error) {
        if (newPaths.length && (await git(root, "rev-parse", "HEAD")).trim() === plan.head) {
          await git(root, "reset", "--quiet", "HEAD", "--", ...newPaths);
        }
        throw error;
      }
      return { commit: (await git(root, "rev-parse", "HEAD")).trim() };
    } finally {
      this.applying.delete(root);
    }
  }
}
