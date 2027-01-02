import { afterEach, describe, expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import contribute from "../index.server";
import { Store } from "./store";
import { managerSummary } from "../shared/contracts";

const tempDirs: string[] = [];
const savedEnv = {
  HEXU_FORGE_GITHUB_REPOS: process.env.HEXU_FORGE_GITHUB_REPOS,
  HEXU_FORGE_GITLAB_PROJECTS: process.env.HEXU_FORGE_GITLAB_PROJECTS,
  HEXU_FORGE_GITHUB_TOKEN: process.env.HEXU_FORGE_GITHUB_TOKEN,
  HEXU_FORGE_GITLAB_TOKEN: process.env.HEXU_FORGE_GITLAB_TOKEN,
};

function restoreEnv() {
  for (const [key, value] of Object.entries(savedEnv)) {
    if (value === undefined) delete process.env[key];
    else process.env[key] = value;
  }
}

function makeTempDir(prefix = "forge-summary-test-"): string {
  const dir = mkdtempSync(path.join(tmpdir(), prefix));
  tempDirs.push(dir);
  return dir;
}

function setupForge(dataDir: string) {
  const handlers = new Map<string, (input: unknown, ctx: unknown) => unknown | Promise<unknown>>();
  const dispose = contribute({
    host: { id: "host-1", label: "Host" },
    dataDir,
    paseo: {},
    handle(contract: { name: string }, handler: (input: unknown, ctx: unknown) => unknown | Promise<unknown>) {
      handlers.set(contract.name, handler);
    },
    addHook: () => () => {},
  } as unknown as PluginServerContext);
  return {
    handler: handlers.get(managerSummary.name)!,
    handlers,
    dispose,
  };
}

afterEach(() => {
  restoreEnv();
  while (tempDirs.length > 0) rmSync(tempDirs.pop()!, { recursive: true, force: true });
});

describe("forge manager.summary contract", () => {
  test("declares managerSummary in manifest and serves clean headless empty-state snapshot", async () => {
    const manifest = JSON.parse(
      readFileSync(path.join(import.meta.dir, "..", "paseo-plugin.json"), "utf8"),
    ) as { id: string; managerSummary?: { id: string; description: string } };
    expect(manifest.managerSummary).toMatchObject({
      id: "forge",
      description: expect.any(String),
    });

    delete process.env.HEXU_FORGE_GITHUB_REPOS;
    delete process.env.HEXU_FORGE_GITLAB_PROJECTS;
    delete process.env.HEXU_FORGE_GITHUB_TOKEN;
    delete process.env.HEXU_FORGE_GITLAB_TOKEN;

    const dataDir = makeTempDir();
    const { handler, dispose } = setupForge(dataDir);
    try {
      expect(handler).toBeDefined();
      const raw = await handler({}, { paseo: {} });
      const parsed = managerSummary.output.parse(raw);
      expect(parsed.id).toBe("forge");
      expect(parsed.version).toBe(1);
      expect(parsed.status).toBe("ok");
      expect(parsed.dataAt).toBeTruthy();
      expect(parsed.warnings).toBeUndefined();
      expect(parsed.summary).toEqual({
        configuredProjectCount: 0,
        providers: {
          github: { projectCount: 0, authConfigured: false, ready: false },
          gitlab: { projectCount: 0, authConfigured: false, ready: false },
        },
        projects: [],
        localReviews: {
          trackedCount: 0,
          viewedFileCount: 0,
          linkedSessionCount: 0,
          unreadableCount: 0,
        },
      });
    } finally {
      dispose();
    }
  });

  test("serves populated headless state and redacts all canary tokens, paths, and session URIs", async () => {
    const ghCanary = "ghp_FIXTURE129";
    const glCanary = "glpat-FIXTURE9D92";
    const pathCanary = "private/secrets/CANARY_DIFF_FILE_PATH.env";
    const sessionCanary = "hexu://agent/CANARY_SESSION_SECRET?host=host-1";
    const urlCredCanary = "https://user:CANARY_URL_PASS@github.com/evil/repo";

    process.env.HEXU_FORGE_GITHUB_REPOS = `hexuai/hexu, hexuai/hexu-ui, ${urlCredCanary}`;
    process.env.HEXU_FORGE_GITLAB_PROJECTS = "acme/platform/core";
    process.env.HEXU_FORGE_GITHUB_TOKEN = ghCanary;
    process.env.HEXU_FORGE_GITLAB_TOKEN = glCanary;

    const dataDir = makeTempDir();
    const store = new Store(dataDir);
    const rev = `${"a".repeat(40)}:${"b".repeat(40)}:${"c".repeat(40)}`;
    store.update(JSON.stringify(["github", "hexuai/hexu", 42]), {
      revision: rev,
      viewed: [pathCanary, "src/index.ts"],
      session: sessionCanary,
    });
    store.update(JSON.stringify(["gitlab", "acme/platform/core", 7]), {
      revision: rev,
      viewed: ["README.md"],
      session: null,
    });

    const { handler, dispose } = setupForge(dataDir);
    try {
      const parsed = managerSummary.output.parse(await handler({}, { paseo: {} }));
      expect(parsed.status).toBe("ok");
      expect(parsed.warnings).toBeUndefined();
      expect(parsed.summary).toEqual({
        configuredProjectCount: 3,
        providers: {
          github: { projectCount: 2, authConfigured: true, ready: true },
          gitlab: { projectCount: 1, authConfigured: true, ready: true },
        },
        projects: [
          { provider: "github", project: "hexuai/hexu" },
          { provider: "github", project: "hexuai/hexu-ui" },
          { provider: "gitlab", project: "acme/platform/core" },
        ],
        localReviews: {
          trackedCount: 2,
          viewedFileCount: 3,
          linkedSessionCount: 1,
          unreadableCount: 0,
        },
      });

      const serialized = JSON.stringify(parsed);
      for (const secret of [ghCanary, glCanary, pathCanary, sessionCanary, "CANARY_URL_PASS", rev]) {
        expect(serialized).not.toContain(secret);
      }
    } finally {
      dispose();
    }
  });

  test("warns when projects lack authentication and returns unavailable when dataDir is unreadable", async () => {
    process.env.HEXU_FORGE_GITHUB_REPOS = "hexuai/hexu";
    delete process.env.HEXU_FORGE_GITHUB_TOKEN;
    delete process.env.HEXU_FORGE_GITLAB_PROJECTS;
    delete process.env.HEXU_FORGE_GITLAB_TOKEN;

    const dataDir = makeTempDir();
    // Corrupt 64-hex review file should be counted without throwing or leaking its contents
    writeFileSync(path.join(dataDir, `${"f".repeat(64)}.json`), "{corrupt CANARY_CORRUPT_SECRET");
    const { handler, dispose } = setupForge(dataDir);
    try {
      const parsed = managerSummary.output.parse(await handler({}, { paseo: {} }));
      expect(parsed.status).toBe("ok");
      expect(parsed.summary).toMatchObject({
        configuredProjectCount: 1,
        providers: {
          github: { projectCount: 1, authConfigured: false, ready: false },
          gitlab: { projectCount: 0, authConfigured: false, ready: false },
        },
        localReviews: {
          trackedCount: 0,
          viewedFileCount: 0,
          linkedSessionCount: 0,
          unreadableCount: 1,
        },
      });
      expect(parsed.warnings?.length).toBe(2);
      expect(JSON.stringify(parsed)).not.toContain("CANARY_CORRUPT_SECRET");
    } finally {
      dispose();
    }

    // Point dataDir at a regular file containing a secret in its filename -> unavailable without leaking path
    const parentDir = makeTempDir();
    const notADir = path.join(parentDir, "CANARY_PATH_SECRET_file");
    writeFileSync(notADir, "not a directory");
    const bad = setupForge(notADir);
    try {
      const parsed = managerSummary.output.parse(await bad.handler({}, { paseo: {} }));
      expect(parsed.status).toBe("unavailable");
      expect(parsed.dataAt).toBeNull();
      expect(parsed.reason).toBeTruthy();
      expect(JSON.stringify(parsed)).not.toContain("CANARY_PATH_SECRET");
    } finally {
      bad.dispose();
    }
  });
});
