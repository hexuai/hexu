import { spawn, type ChildProcess } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { homedir, tmpdir } from "node:os";
import path from "node:path";
import type { Failure } from "../shared/contracts";
import { errorSummary, stopping } from "./sortie";

/** A plugin RPC may take 30 s. The first start downloads Sortie Manager, which can take longer. */
export const managerLimits = { waitMs: 20_000 };
const signInLink = /^open (http:\/\/127\.0\.0\.1:\d{1,5}\/login#[\w-]+)$/m;

type Result = { url: string; error: Failure | null };
let manager: { child: ChildProcess; result: Promise<Result> } | null = null;

function freePort() {
  return new Promise<number>((resolve, reject) => {
    const server = createServer();
    server.on("error", reject).listen(0, "127.0.0.1", () => {
      const address = server.address();
      server.close(() => resolve(typeof address === "object" && address ? address.port : 0));
    });
  });
}

async function startManager() {
  const port = await freePort();
  // Sortie prints the private link only if it cannot open a browser itself.
  const noBrowser = mkdtempSync(path.join(tmpdir(), "paseo-sortie-"));
  for (const opener of ["xdg-open", "open"])
    writeFileSync(path.join(noBrowser, opener), "#!/bin/sh\nexit 1\n", { mode: 0o700 });
  const bun = path.join(homedir(), ".bun", "bin");
  const child = spawn("sortie", ["manager"], {
    stdio: ["ignore", "pipe", "pipe"],
    signal: stopping.signal,
    env: {
      ...process.env,
      SORTIE_MANAGER_PORT: String(port),
      PATH: [noBrowser, ...(existsSync(bun) ? [bun] : []), process.env.PATH].join(path.delimiter),
    },
  });
  const result = new Promise<Result>((resolve) => {
    let stdout = "";
    let stderr = "";
    child.stdout.setEncoding("utf8").on("data", (chunk: string) => {
      stdout = (stdout + chunk).slice(-4096);
      const link = signInLink.exec(stdout.slice(0, stdout.lastIndexOf("\n") + 1));
      if (link && link[1].startsWith(`http://127.0.0.1:${port}/`)) resolve({ url: link[1], error: null });
    });
    child.stderr.setEncoding("utf8").on("data", (chunk: string) => {
      stderr = (stderr + chunk).slice(-4096);
    });
    const ended = (cause?: NodeJS.ErrnoException) => {
      if (manager?.child === child) manager = null;
      rmSync(noBrowser, { recursive: true, force: true });
      resolve({
        url: "",
        error: {
          summary:
            cause?.code === "ENOENT"
              ? "Sortie was not found on the daemon’s PATH."
              : "Sortie Manager could not start.",
          details: stderr.includes("#") ? "" : errorSummary(stderr),
        },
      });
    };
    child.on("error", ended).on("close", () => ended());
  });
  return { child, result };
}

let starting: ReturnType<typeof startManager> | null = null;

/** Starts Sortie Manager once and returns its sign-in link. It runs until the plugin stops. */
export async function openManager() {
  if (!manager) {
    starting ??= startManager().finally(() => {
      starting = null;
    });
    const started = await starting;
    if (started.child.exitCode === null && !started.child.killed) manager = started;
    return waitFor(started.result);
  }
  return waitFor(manager.result);
}

async function waitFor(result: Promise<Result>) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const ready = await Promise.race([
    result,
    new Promise<null>((resolve) => {
      timer = setTimeout(() => resolve(null), managerLimits.waitMs);
    }),
  ]);
  clearTimeout(timer);
  return ready ? { pending: false, ...ready } : { pending: true, url: "", error: null };
}
