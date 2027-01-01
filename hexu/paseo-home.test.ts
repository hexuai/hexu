import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readlinkSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { homeLink, linkedHome, linkHome } from "./paseo-home.ts";

let user = "";
const hexuHomeBefore = process.env.HEXU_HOME;

beforeEach(() => {
  user = mkdtempSync(join(tmpdir(), "hexu-home-test-"));
  delete process.env.HEXU_HOME;
});

afterEach(() => {
  rmSync(user, { recursive: true, force: true });
  if (hexuHomeBefore !== undefined) process.env.HEXU_HOME = hexuHomeBefore;
  else delete process.env.HEXU_HOME;
});

describe("link to the Paseo home", () => {
  test("shares ~/.paseo and is created once", () => {
    const shared = join(user, ".paseo");
    expect(linkedHome(user)).toBe(shared);
    expect(existsSync(homeLink(user))).toBe(false);

    expect(linkHome(user)).toBe(true);
    writeFileSync(join(shared, "config.json"), "{}");
    expect(existsSync(join(user, ".hexu", "paseo", "config.json"))).toBe(true);
    expect(linkedHome(user)).toBe(shared);
    expect(linkHome(user)).toBe(false);
    if (process.platform !== "win32") {
      for (const dir of [shared, join(user, ".hexu")]) expect(statSync(dir).mode & 0o777).toBe(0o700);
    }
  });

  test("a folder in place of the link is a home of its own", () => {
    mkdirSync(homeLink(user), { recursive: true });
    expect(linkHome(user)).toBe(false);
    expect(linkedHome(user)).toBe(homeLink(user));
    expect(existsSync(join(user, ".paseo"))).toBe(false);
  });

  test.skipIf(process.platform === "win32")("a link elsewhere is followed once and must lead to a folder", () => {
    const drive = join(user, "drive");
    const state = join(user, "state");
    mkdirSync(state);
    symlinkSync(state, drive);
    mkdirSync(join(user, ".hexu"));
    symlinkSync("../drive", homeLink(user));
    expect(linkedHome(user)).toBe(drive);
    expect(linkHome(user)).toBe(false);

    rmSync(state, { recursive: true });
    expect(() => linkHome(user)).toThrow("which is not a folder");
    expect(existsSync(state)).toBe(false);
    expect(existsSync(join(user, ".paseo"))).toBe(false);
  });

  test("HEXU_HOME moves the link", () => {
    process.env.HEXU_HOME = join(user, "other");
    expect(homeLink(user)).toBe(join(user, "other", "paseo"));
    process.env.HEXU_HOME = "~/state";
    expect(homeLink(user)).toBe(join(user, "state", "paseo"));
  });
});

describe("hexu commands", () => {
  const hexu = (args: string[], env: Record<string, string> = {}) =>
    spawnSync(process.execPath, [join(import.meta.dir, "index.ts"), ...args], {
      env: { PATH: process.env.PATH ?? "", HOME: user, USERPROFILE: user, HEXU_PREFIX: join(user, ".local"), ...env },
      encoding: "utf8",
    });

  test("only a command that changes the installation creates the link, and only for the default home", () => {
    const other = join(user, "other");
    expect(hexu(["status"]).status).toBe(0);
    hexu(["migrate", "--fix", "--yes", "--dry-run"]);
    hexu(["start", "--home", other]);
    hexu(["start"], { PASEO_HOME: other });
    expect(readdirSync(user)).not.toContain(".hexu");

    // Nothing is installed here, so the command itself fails.
    const started = hexu(["start"]);
    expect(started.status).not.toBe(0);
    expect(started.stderr).toContain(`linked ${homeLink(user)} to ~/.paseo`);
    expect(readlinkSync(homeLink(user))).toBe(join(user, ".paseo"));
    expect(hexu(["status", "-o", "text"]).stdout).toContain(
      `home: ${join(user, ".paseo")} (linked as ${homeLink(user)})`,
    );
  });

  test.skipIf(process.platform === "win32")("starts no daemon while the link leads to a missing folder", () => {
    mkdirSync(join(user, ".hexu"));
    symlinkSync(join(user, "gone"), homeLink(user));
    const started = hexu(["start"]);
    expect(started.status).not.toBe(0);
    expect(started.stderr).toContain("which is not a folder");
    expect(existsSync(join(user, "gone"))).toBe(false);
  });
});
