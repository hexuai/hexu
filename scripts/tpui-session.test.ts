import { expect, test } from "bun:test";
import { dumpTimeoutDiagnostics } from "./tpui-session.ts";

test("dumpTimeoutDiagnostics captures metadata and thread stacks for a live process", async () => {
  const child = Bun.spawn([process.execPath, "-e", "setTimeout(() => {}, 30_000)"], {
    stdout: "ignore",
    stderr: "ignore",
  });
  try {
    let output = "";
    dumpTimeoutDiagnostics(child.pid, "60.0", "tpui-script: start 1/7 warm (16s)", (chunk) => {
      output += chunk;
    });
    expect(output).toContain(`[tpui-session] timeout after 60.0s (pid=${child.pid}, last progress: tpui-script: start 1/7 warm (16s))`);
    if (process.platform === "linux") {
      expect(output).toContain("[tpui-session] exe:");
      expect(output).toContain("[tpui-session] cmdline:");
      expect(output).toContain("[tpui-session] status:");
      expect(output).toContain(`Pid:\t${child.pid}`);
      expect(
        output.includes("[tpui-session] gdb thread apply all bt:") ||
          output.includes(`[tpui-session] /proc/${child.pid}/task stacks:`),
      ).toBe(true);
    }
  } finally {
    child.kill("SIGKILL");
    await child.exited;
  }
});
