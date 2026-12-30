import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { runGuest } from "./microvm-guest";

test.skipIf(process.platform !== "linux")("guest unpacks a disposable copy and passes a multi-block prompt literally", () => {
  const dir = mkdtempSync(join(tmpdir(), "tp-guest-"));
  try {
    const src = join(dir, "checkout");
    const guest = join(dir, "guest");
    const archive = join(dir, "workspace.tar");
    const input = join(dir, "request.bin");
    mkdirSync(src);
    writeFileSync(join(src, "file"), "host");
    expect(Bun.spawnSync(["/usr/bin/tar", "-cf", archive, "-C", src, "."]).exitCode).toBe(0);
    const prompt = "a".repeat(4096) + "\n$(echo expanded) ' ;";
    const argv = [process.execPath, "-e", 'await Bun.write("file", process.argv.at(-1))', "--", prompt];
    const record = JSON.stringify({ id: "test", argv });
    writeFileSync(input, record + "\n" + "\0".repeat(511));
    expect(runGuest(input, archive, guest)).toBe(0);
    expect(readFileSync(join(src, "file"), "utf8")).toBe("host");
    expect(readFileSync(join(guest, "file"), "utf8")).toBe(prompt);
    writeFileSync(input, record);
    expect(() => runGuest(input, archive, guest)).toThrow("Invalid guest request");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
