// The state folder of hexu and its link to the Paseo home. Keep in step with native/hexu-ui/install/paseo_home.rs.
import { lstatSync, mkdirSync, readlinkSync, statSync, symlinkSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fail } from "./errors.ts";

/** `HEXU_HOME`, or `.hexu` in the folder of the user. */
export function hexuHome(user = homedir()): string {
  const dir = process.env.HEXU_HOME;
  if (!dir) return join(user, ".hexu");
  return dir === "~" || dir.startsWith("~/") ? join(user, dir.slice(1)) : resolve(dir);
}

/** The link to the Paseo home. */
export function homeLink(user = homedir()): string {
  return join(hexuHome(user), "paseo");
}

/**
 * The Paseo home when neither `--home` nor `PASEO_HOME` names one: where the link leads, or `~/.paseo`.
 * A real folder in place of the link is a home of its own. Follows one link only, as Paseo stores
 * paths below its home.
 */
export function linkedHome(user = homedir()): string {
  const link = homeLink(user);
  if (isLink(link)) return resolve(dirname(link), readlinkSync(link));
  return isFolder(link) ? link : join(user, ".paseo");
}

/**
 * Creates the link, and `~/.paseo` if it is missing. Returns whether the link is new.
 * Fails if an existing link leads to a folder that is gone: a daemon there would begin an empty home.
 */
export function linkHome(user = homedir()): boolean {
  const link = homeLink(user);
  const shared = join(user, ".paseo");
  const existing = lstatSync(link, { throwIfNoEntry: false }) !== undefined;
  const target = existing ? linkedHome(user) : shared;
  if (target === shared) privateFolder(shared);
  if (isFolder(link)) return false;
  if (existing) {
    fail(
      "not_found",
      isLink(link) ? `${link} leads to ${target}, which is not a folder` : `${link} is not a folder or a link to one`,
      "connect the drive, or delete it to use ~/.paseo again",
    );
  }
  privateFolder(hexuHome(user));
  try {
    // Windows allows junctions to all users, symbolic links only to some.
    symlinkSync(shared, link, "junction");
  } catch (error) {
    if (isFolder(link)) return false; // Another hexu was faster.
    throw error;
  }
  return true;
}

export function isLink(path: string): boolean {
  try {
    return lstatSync(path).isSymbolicLink();
  } catch {
    return false;
  }
}

function isFolder(path: string): boolean {
  try {
    return statSync(path).isDirectory();
  } catch {
    return false;
  }
}

function privateFolder(path: string): void {
  if (!isFolder(path)) mkdirSync(path, { recursive: true, mode: 0o700 });
}
