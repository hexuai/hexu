#!/usr/bin/env node
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "..");
const src = join(root, "native", "tp3-napi", "tp3_native.c");
const out = join(root, "native", "tp3-napi", "tp3_native.node");

function findNodeIncludeDir() {
  const candidates = [
    process.env.NODE_INCLUDE_DIR,
    "/usr/include/node",
    "/usr/local/include/node",
    join(dirname(process.execPath), "..", "include", "node"),
  ].filter(Boolean);
  for (const dir of candidates) {
    if (existsSync(join(dir, "node_api.h"))) {
      return dir;
    }
  }
  throw new Error(
    `Could not locate node_api.h (checked: ${candidates.join(", ")}). Set NODE_INCLUDE_DIR.`,
  );
}

const includeDir = findNodeIncludeDir();
const cc = process.env.CC || "cc";
const args =
  process.platform === "darwin"
    ? ["-O3", "-fPIC", "-pthread", "-dynamiclib", "-undefined", "dynamic_lookup", `-I${includeDir}`, src, "-o", out]
    : ["-O3", "-fPIC", "-pthread", "-shared", "-Wall", "-Wextra", `-I${includeDir}`, src, "-o", out];

console.log(`Building TP3 native N-API addon: ${cc} ${args.join(" ")}`);
execFileSync(cc, args, { stdio: "inherit" });
console.log(`Built ${out}`);
