import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, test } from "bun:test";
import { isKeepAgentsUnsupported, reload, restart } from "./daemon.ts";

const tempDirs: string[] = [];

function makeTempDir(): string {
  const dir = mkdtempSync(join(tmpdir(), "tp-daemon-test-"));
  tempDirs.push(dir);
  return dir;
}

afterEach(() => {
  for (const dir of tempDirs.splice(0)) rmSync(dir, { recursive: true, force: true });
});

describe("isKeepAgentsUnsupported", () => {
  test("recognizes AGENTS_KEEP_UNSUPPORTED and older CLI unknown option errors", () => {
    expect(isKeepAgentsUnsupported('{"error":{"code":"AGENTS_KEEP_UNSUPPORTED"}}')).toBe(true);
    expect(isKeepAgentsUnsupported("error: unknown option '--keep-agents'")).toBe(true);
    expect(isKeepAgentsUnsupported("connection refused")).toBe(false);
  });
});

describe("tp daemon reload and restart handover", () => {
  test("reload calls paseo daemon restart and returns old and new worker PIDs", () => {
    if (process.platform === "win32") return;
    const dir = makeTempDir();
    const logPath = join(dir, "invocations.log");
    const fakeBin = join(dir, "paseo-tp");
    writeFileSync(
      fakeBin,
      `#!/bin/sh
echo "$@" >> ${JSON.stringify(logPath)}
case "$2" in
  status)
    if grep -q "^daemon restart " ${JSON.stringify(logPath)} 2>/dev/null; then
      printf '{"pid":101,"listen":"127.0.0.1:6767","workerPid":202}\\n'
    else
      printf '{"pid":101,"listen":"127.0.0.1:6767","workerPid":201}\\n'
    fi
    ;;
  restart)
    printf '{"action":"restarted","previousWorkerPid":201,"workerPid":202}\\n'
    ;;
  *)
    exit 1
    ;;
esac
`,
    );
    chmodSync(fakeBin, 0o755);

    const out = reload(fakeBin, ["--home", dir], () => {});
    expect(out.daemon.running).toBe(true);
    expect(out.daemon.pid).toBe(101);
    expect(out.previous_worker_pid).toBe(201);
    expect(out.worker_pid).toBe(202);

    const calls = readFileSync(logPath, "utf8").trim().split("\n");
    expect(calls[1]).toContain("daemon restart --timeout 120 --home");
  });

  test("restart requests --keep-terminals --keep-agents and falls back when unsupported", () => {
    if (process.platform === "win32") return;
    const dir = makeTempDir();
    const logPath = join(dir, "invocations.log");
    const fakeBin = join(dir, "paseo-tp");
    writeFileSync(
      fakeBin,
      `#!/bin/sh
echo "$@" >> ${JSON.stringify(logPath)}
case "$2" in
  status)
    printf '{"pid":101,"listen":"127.0.0.1:6767","workerPid":201}\\n'
    ;;
  stop)
    case "$*" in
      *--keep-agents*)
        printf '{"error":{"code":"AGENTS_KEEP_UNSUPPORTED"}}\\n' >&2
        exit 1
        ;;
      *)
        printf '{"action":"stopped","pid":101}\\n'
        ;;
    esac
    ;;
  start)
    printf '{"pid":303,"listen":"127.0.0.1:6767","workerPid":404}\\n'
    ;;
  *)
    exit 1
    ;;
esac
`,
    );
    chmodSync(fakeBin, 0o755);

    const out = restart(fakeBin, ["--home", dir], () => {});
    expect(out.running).toBe(true);
    expect(out.pid).toBe(303);

    const calls = readFileSync(logPath, "utf8").trim().split("\n");
    expect(calls.some((line) => line.includes("stop --keep-terminals --keep-agents"))).toBe(true);
    expect(calls.some((line) => line.includes("stop --keep-terminals --timeout 120"))).toBe(true);
  });

  test("restart rejects malformed configuration before stopping the daemon", () => {
    if (process.platform === "win32") return;
    const dir = makeTempDir();
    const fakeBin = join(dir, "paseo-tp");
    writeFileSync(fakeBin, `#!/bin/sh
echo "$2" >> "$0.log"
echo '{"pid":101,"listen":"127.0.0.1:6770"}'
`, { mode: 0o755 });
    writeFileSync(join(dir, "config.json"), "{");
    expect(() => restart(fakeBin, ["--home", dir], () => {})).toThrow(/not valid JSON/);
    expect(readFileSync(fakeBin + ".log", "utf8")).toBe("status\n");
  });

  test("restart restores previous binary when replacement fails to start", () => {
    if (process.platform === "win32") return;
    const dir = makeTempDir();
    const logPath = join(dir, "recovery.log");
    const newBin = join(dir, "paseo-tp-new");
    const oldBin = join(dir, "paseo-tp-old");

    writeFileSync(
      newBin,
      `#!/bin/sh
echo "new:$@" >> ${JSON.stringify(logPath)}
case "$2" in
  status)
    printf '{"pid":101,"listen":"127.0.0.1:6767","workerPid":201}\\n'
    ;;
  stop)
    printf '{"action":"stopped","pid":101}\\n'
    ;;
  start)
    printf '{"error":{"message":"new binary crashed"}}\\n' >&2
    exit 1
    ;;
esac
`,
    );
    writeFileSync(
      oldBin,
      `#!/bin/sh
echo "old:$@" >> ${JSON.stringify(logPath)}
case "$2" in
  start)
    printf '{"pid":505,"listen":"127.0.0.1:6767","workerPid":606}\\n'
    ;;
esac
`,
    );
    chmodSync(newBin, 0o755);
    chmodSync(oldBin, 0o755);

    expect(() => restart(newBin, ["--home", dir], () => {}, { previousBinary: oldBin })).toThrow(
      /^replacement daemon failed \(.*\); restored previous daemon PID 505$/,
    );
    const calls = readFileSync(logPath, "utf8").trim().split("\n");
    expect(calls.some((line) => line.startsWith("old:daemon start "))).toBe(true);
  });
});
