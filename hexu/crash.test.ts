import { expect, test } from "bun:test";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

function inTempState(run: (state: string, crashes: string) => void): void {
  const state = mkdtempSync(join(tmpdir(), "hexu-crash-test-"));
  try {
    run(state, join(state, "hexu-ui", "crashes", "hexu"));
  } finally {
    rmSync(state, { recursive: true, force: true });
  }
}

function child(state: string, code: string, environment = "production"): ReturnType<typeof Bun.spawnSync> {
  return Bun.spawnSync(
    [process.execPath, "-e", `
      import { watchCrashes } from "./crash.ts";
      import { parse, report } from "./cli.ts";
      let command = "";
      const record = watchCrashes("1.2.3", report, () => command);
      const error = new TypeError("token=private-value");
      const frame = "    at privateUser (/home/privateUser/install/hexu/index.ts:9:1)";
      error.stack = [error.toString(), ...Array(15).fill(frame), " ".repeat(20000)].join("\\n");
      ${code}
    `],
    { cwd: import.meta.dir, env: { ...process.env, XDG_STATE_HOME: state, NODE_ENV: environment } },
  );
}

test.each([
  ["uncaught exception", "setTimeout(() => { throw error; }, 0)", "Uncaught exception"],
  ["unhandled rejection", "Promise.reject(error)", "Unhandled rejection"],
  ["top-level failure", 'try { throw error; } catch (failure) { report(failure, () => record(failure)); }', "Uncaught exception"],
])("records %s privately before exit", (_name, code, message) => {
  inTempState((state, crashes) => {
    const result = child(state, code);
    expect(result.exitCode).toBe(1);
    const files = readdirSync(crashes);
    expect(files).toHaveLength(1);
    expect(files[0]).toEndWith(".json");
    const path = join(crashes, files[0]);
    if (process.platform !== "win32") expect(statSync(path).mode & 0o777).toBe(0o600);
    const body = readFileSync(path, "utf8");
    expect(body.length).toBeLessThan(4096);
    expect(body).not.toContain("private-value");
    expect(body).not.toContain("privateUser");
    expect(JSON.parse(body)).toMatchObject({
      kind: "cli", message: `${message} (TypeError)`, location: "hexu/index.ts:9:1",
      frames: Array(12).fill("hexu/index.ts:9:1"), count: 1, ended: true, version: "1.2.3",
    });
  });
});

test("normal usage and filesystem errors keep their exit codes without producing crashes", () => {
  inTempState((state, crashes) => {
    const run = (code: string) => child(state, `
      try { ${code} } catch (failure) { report(failure, () => record(failure)); }
    `);
    expect(run('parse(["--invalid-flag"])').exitCode).toBe(2);
    expect(run('throw Object.assign(new Error("missing"), { code: "ENOENT" })').exitCode).toBe(9);
    expect(existsSync(crashes)).toBe(false);
  });
});

test("test mode suppresses crash recording", () => {
  inTempState((state, crashes) => {
    expect(child(state, "Promise.reject(error)", "test").exitCode).toBe(1);
    expect(existsSync(crashes)).toBe(false);
  });
});

test("records only the canonical command for a crash without source frames", () => {
  inTempState((state, crashes) => {
    const result = child(state, `
      command = parse(["rollback", "private-release-tag"]).command;
      error.stack = error.toString();
      report(error, () => record(error));
    `);
    expect(result.exitCode).toBe(1);
    const files = readdirSync(crashes);
    expect(files).toHaveLength(1);
    const log = readFileSync(join(crashes, files[0]), "utf8");
    expect(log).not.toContain("private-release-tag");
    expect(JSON.parse(log)).toMatchObject({
      message: "Uncaught exception (TypeError) in hexu rollback",
      frames: [],
    });
  });
});
