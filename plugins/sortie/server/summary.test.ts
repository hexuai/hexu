import { afterAll, beforeEach, describe, expect, test } from "bun:test";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import contribute from "../index.server";
import { managerSummary } from "../shared/contracts";
import { buildSortieSummary, MAX_SORTIE_SUMMARY_BYTES } from "./summary";

const bin = mkdtempSync(path.join(tmpdir(), "sortie-summary-"));
const originalPath = process.env.PATH;

function fakeSortie(body: string) {
  const file = path.join(bin, "sortie");
  writeFileSync(file, `#!${process.execPath}\n${body}\n`);
  chmodSync(file, 0o755);
}

beforeEach(() => {
  process.env.PATH = bin;
});

function setupHandler() {
  const handlers = new Map<string, (input: unknown, ctx: unknown) => Promise<unknown>>();
  const dispose = contribute({
    host: { id: "host", label: "Host" },
    dataDir: bin,
    paseo: {},
    handle(contract: { name: string }, handler: (input: unknown, ctx: unknown) => Promise<unknown>) {
      handlers.set(contract.name, handler);
    },
    addHook: () => () => {},
  } as unknown as PluginServerContext);
  return { handler: handlers.get(managerSummary.name)!, dispose };
}

const { handler, dispose } = setupHandler();

afterAll(() => {
  dispose();
  process.env.PATH = originalPath;
  rmSync(bin, { recursive: true, force: true });
});

describe("sortie manager.summary contract", () => {
  test("declares managerSummary in manifest, enforces daemon.manage permission, and serves counts under 8192 B", async () => {
    const manifest = JSON.parse(
      readFileSync(path.join(import.meta.dir, "..", "paseo-plugin.json"), "utf8"),
    ) as { managerSummary?: { id: string; description: string } };
    expect(manifest.managerSummary).toMatchObject({
      id: "sortie",
      description: expect.any(String),
    });
    expect(managerSummary.permissions).toEqual(["daemon.manage"]);

    fakeSortie(
      `process.stdout.write(JSON.stringify({ items: [{ id: "20261230-123456", name: "ci", machine: "running", backend: "ssh", profile: "shell", branch: "main", created: "2026-12-30T12:00:00Z" }] }));`,
    );
    const parsed = managerSummary.output.parse(await handler({}, { paseo: {} }));
    expect(parsed.id).toBe("sortie");
    expect(parsed.version).toBe(1);
    expect(parsed.status).toBe("ok");
    expect(parsed.dataAt).toBeTruthy();
    expect(parsed.summary).toMatchObject({
      available: true,
      sessionCount: 1,
      machines: { running: 1 },
      backends: { ssh: 1 },
      profiles: { shell: 1 },
    });
    expect(Buffer.byteLength(JSON.stringify(parsed), "utf8")).toBeLessThan(8192);
  });

  test("returns static redacted unavailable reason when sortie CLI is missing or fails with secret stderr", async () => {
    const apiKeyCanary = "sk-FIXTURE9A4CA";
    const bearerCanary = "CANARY_SORTIE_BEARER_TOKEN";
    const urlPassCanary = "CANARY_SORTIE_URL_PASS";
    const pathCanary = "/home/alice/CANARY_PRIVATE_SORTIE_DIR/id_rsa";
    const cmdCanary = "CANARY_RAW_CMD_STDOUT_LINE";

    rmSync(path.join(bin, "sortie"), { force: true });
    const missing = managerSummary.output.parse(await handler({}, { paseo: {} }));
    expect(missing.id).toBe("sortie");
    expect(missing.status).toBe("unavailable");
    expect(missing.reason).toBe("Sortie CLI was not found on this host.");
    expect(Buffer.byteLength(JSON.stringify(missing), "utf8")).toBeLessThan(8192);
    expect(JSON.stringify(missing)).not.toContain(bin);

    // Failing CLI with secret tokens, URL credentials, private paths, and raw output in stderr.
    fakeSortie(
      `process.stderr.write(${JSON.stringify(
        JSON.stringify({
          error: {
            kind: "error",
            message: `auth failed Bearer ${bearerCanary} ${apiKeyCanary} https://user:${urlPassCanary}@internal.example/api ${pathCanary} ${cmdCanary}`,
          },
        }) + "\n",
      )}); process.exit(2);`,
    );
    const failed = managerSummary.output.parse(await handler({}, { paseo: {} }));
    expect(failed.status).toBe("unavailable");
    expect(failed.reason).toBe("Sortie CLI failed to list sessions.");
    const failedJson = JSON.stringify(failed);
    expect(Buffer.byteLength(failedJson, "utf8")).toBeLessThan(8192);
    for (const secret of [apiKeyCanary, bearerCanary, urlPassCanary, pathCanary, cmdCanary]) {
      expect(failedJson).not.toContain(secret);
    }

    // Direct unit test ensuring raw error.summary carrying secrets is never forwarded verbatim.
    const directErr = managerSummary.output.parse(
      buildSortieSummary({
        pending: false,
        snapshot: null,
        error: {
          summary: `raw error Bearer ${bearerCanary} ${apiKeyCanary} https://u:${urlPassCanary}@host ${pathCanary} ${cmdCanary}`,
          details: `details ${apiKeyCanary}`,
        },
      }),
    );
    expect(directErr.status).toBe("unavailable");
    expect(directErr.reason).toBe("Sortie session summary unavailable.");
    const directErrJson = JSON.stringify(directErr);
    expect(Buffer.byteLength(directErrJson, "utf8")).toBeLessThan(8192);
    for (const secret of [apiKeyCanary, bearerCanary, urlPassCanary, pathCanary, cmdCanary]) {
      expect(directErrJson).not.toContain(secret);
    }
  });

  test("redacts canary secrets, paths, credentials, and raw warnings in populated snapshots and enforces < 8192 B cap", async () => {
    const apiKeyCanary = "sk-FIXTURE9FD2B";
    const ghpCanary = "ghp_FIXTURE2EE";
    const bearerCanary = "CANARY_BEARER_HEADER_SECRET";
    const urlCredCanary = "CANARY_URL_CRED_SECRET";
    const privatePathCanary = "/home/alice/CANARY_SECRET_KEY/config.toml";
    const winPathCanary = "C:\\Users\\alice\\CANARY_WIN_SECRET\\key.pem";
    const emailCanary = "alice.canary@secret.example.com";
    const cmdCanary = "CANARY_RAW_STDERR_COMMAND_OUTPUT";
    const promptCanary = "CANARY_PROMPT_SECRET_BODY";
    const machineStateCanary = "CANARY_MACHINE_STATE_SECRET";

    // Build 120 sessions including adversarial canaries and oversized strings.
    const items = Array.from({ length: 120 }, (_, i) => {
      const sec = String(i % 60).padStart(2, "0");
      const min = String(Math.floor(i / 60)).padStart(2, "0");
      return {
        id: `20261230-12${min}${sec}`,
        name:
          i === 0
            ? `job Bearer ${bearerCanary} ${apiKeyCanary} ${privatePathCanary} prompt=${promptCanary}`
            : `worker-${i}-${"a".repeat(180)}`,
        machine: i === 0 ? `weird-${machineStateCanary}` : "running",
        backend: i === 0 ? `ssh https://u:${urlCredCanary}@host.test` : `backend-${i % 25}`,
        profile: i === 0 ? `shell ${ghpCanary} ${winPathCanary}` : `profile-${i % 25}`,
        repo: `secret-org/CANARY_REPO_SECRET_${i}`,
        branch: i === 0 ? `feat/${emailCanary} $(echo ${cmdCanary})` : `branch-${i}-${"b".repeat(180)}`,
        created: i === 0 ? `not-a-date ${apiKeyCanary}` : "2026-12-30T12:00:00Z",
      };
    });

    const stderrWarnings = [
      `warning: curl -H "Authorization: Bearer ${bearerCanary}" https://u:${urlCredCanary}@host.test`,
      `warning: cannot read ${privatePathCanary} with key ${apiKeyCanary} ${cmdCanary}`,
      `warning: 20261230-120000: machine status unknown: ${ghpCanary} ${promptCanary}`,
    ].join("\n") + "\n";

    fakeSortie(
      `process.stderr.write(${JSON.stringify(stderrWarnings)}); process.stdout.write(${JSON.stringify(JSON.stringify({ items }))});`,
    );

    const parsed = managerSummary.output.parse(await handler({}, { paseo: {} }));
    expect(parsed.status).toBe("ok");
    expect(parsed.summary).toMatchObject({
      available: true,
      sessionCount: 120,
      warningCount: 2,
    });
    expect(parsed.warnings).toEqual([
      "Sortie CLI reported 2 warning(s) while listing sessions.",
    ]);

    const serialized = JSON.stringify(parsed);
    expect(Buffer.byteLength(serialized, "utf8")).toBeLessThan(MAX_SORTIE_SUMMARY_BYTES);
    expect(Buffer.byteLength(serialized, "utf8")).toBeLessThan(8192);

    for (const secret of [
      apiKeyCanary,
      ghpCanary,
      bearerCanary,
      urlCredCanary,
      privatePathCanary,
      winPathCanary,
      emailCanary,
      cmdCanary,
      promptCanary,
      machineStateCanary,
      "CANARY_REPO_SECRET_0",
    ]) {
      expect(serialized).not.toContain(secret);
    }
  });
});
