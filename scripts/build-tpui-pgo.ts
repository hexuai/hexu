#!/usr/bin/env bun
/**
 * 2-stage LLVM Profile-Guided Optimization (PGO) + target-cpu=native build pipeline for `native/tpui`.
 *
 * Usage:
 *   bun scripts/build-tpui-pgo.ts                 # Build PGO-optimized `tpui` (release profile)
 *   bun scripts/build-tpui-pgo.ts --profile=bench-fast
 *   bun scripts/build-tpui-pgo.ts --compare       # Build baseline & PGO and run alternating perf stat A/B
 */
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "..");
const tpuiDir = join(root, "native", "tpui");

const args = process.argv.slice(2);
const compareMode = args.includes("--compare");
const keepProf = args.includes("--keep-prof");
const macosApp = args.includes("--macos-app");
const profileArg = args.find((a) => a.startsWith("--profile="))?.split("=")[1] ?? "release";
const targetDir =
  args.find((a) => a.startsWith("--target-dir="))?.split("=")[1] ?? "/tmp/tpui-pgo-target";
const binDirName = profileArg === "release" ? "release" : profileArg;

function findLlvmProfdata(): string {
  if (process.env.LLVM_PROFDATA && existsSync(process.env.LLVM_PROFDATA)) {
    return process.env.LLVM_PROFDATA;
  }
  const sysroot = execFileSync("rustc", ["--print", "sysroot"], { encoding: "utf8" }).trim();
  const candidates = [
    join(sysroot, "lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-profdata"),
    join(sysroot, "lib/rustlib/aarch64-apple-darwin/bin/llvm-profdata"),
    join(sysroot, "lib/rustlib/x86_64-apple-darwin/bin/llvm-profdata"),
    "/usr/bin/llvm-profdata",
  ];
  for (const c of candidates) {
    if (existsSync(c)) return c;
  }
  if (process.platform === "darwin") {
    try {
      const found = execFileSync("xcrun", ["--find", "llvm-profdata"], { encoding: "utf8" }).trim();
      if (found && existsSync(found)) return found;
    } catch {
      // Fall through
    }
  }
  return "llvm-profdata";
}

function runCargo(
  cargoArgs: string[],
  rustflags: string,
  extraEnv?: Record<string, string>,
): void {
  const existing = process.env.RUSTFLAGS ? `${process.env.RUSTFLAGS} ` : "";
  const env = {
    ...process.env,
    RUSTFLAGS: `${existing}${rustflags}`.trim(),
    ...extraEnv,
  };
  console.log(`$ RUSTFLAGS="${env.RUSTFLAGS}" cargo ${cargoArgs.join(" ")}`);
  execFileSync("cargo", cargoArgs, { cwd: tpuiDir, env, stdio: "inherit" });
}

function findTestBin(tdir: string, profileDir: string): string | null {
  const depsDir = join(tdir, profileDir, "deps");
  if (!existsSync(depsDir)) return null;
  const entries = readdirSync(depsDir)
    .filter((f) => f.startsWith("tpui-") && !f.endsWith(".d") && !f.endsWith(".rmeta"))
    .map((f) => join(depsDir, f));
  return entries[0] ?? null;
}

function runBenchAndDigest(binPath: string, label: string): { summary: string } {
  const xdg = mkdtempSync(join(tmpdir(), "tpui-pgo-xdg-"));
  try {
    const env = {
      ...process.env,
      XDG_CONFIG_HOME: xdg,
      XDG_DATA_HOME: xdg,
      XDG_CACHE_HOME: xdg,
      XDG_STATE_HOME: xdg,
    };
    if (process.platform === "linux") {
      const perfProc = spawnSync(
        "perf",
        ["stat", "-e", "instructions:u,cycles:u", "--", binPath, "--bench"],
        { env, encoding: "utf8" },
      );
      const out = `${perfProc.stdout ?? ""}`.trim();
      const err = `${perfProc.stderr ?? ""}`;
      const ins = err.match(/([\d,]+)\s+instructions:u/)?.[1] ?? "?";
      const cyc = err.match(/([\d,]+)\s+cycles:u/)?.[1] ?? "?";
      const summary = `[${label}] ins=${ins} cyc=${cyc}\n${out}`;
      console.log(summary);
      return { summary };
    }
    const benchProc = spawnSync(binPath, ["--bench"], { env, encoding: "utf8" });
    const summary = `[${label}]\n${(benchProc.stdout ?? "").trim()}`;
    console.log(summary);
    return { summary };
  } finally {
    rmSync(xdg, { recursive: true, force: true });
  }
}

const llvmProfdata = findLlvmProfdata();
const profDir = join(targetDir, "pgo-raw");
const mergedProf = join(targetDir, "pgo-merged.profdata");
rmSync(profDir, { recursive: true, force: true });
mkdirSync(profDir, { recursive: true });

try {
  // Optional baseline build for alternating A/B comparison
  const baseTargetDir = `${targetDir}-base`;
  const baseBin = join(baseTargetDir, binDirName, "tpui");
  if (compareMode) {
    console.log("\n=== [0/4] Building baseline (non-PGO, target-cpu=native) tpui ===");
    runCargo(
      ["build", "--profile", profileArg, "--locked", "--target-dir", baseTargetDir, "--bin", "tpui"],
      "-Ctarget-cpu=native",
    );
  }

  // Stage 1: Instrumented build (binary + wire test harness)
  console.log("\n=== [1/4] Building PGO-instrumented tpui ===");
  const genTargetDir = `${targetDir}-gen`;
  const genFlags = `-Cprofile-generate=${profDir} -Ctarget-cpu=native`;
  runCargo(
    ["build", "--profile", profileArg, "--locked", "--target-dir", genTargetDir, "--bin", "tpui"],
    genFlags,
  );
  runCargo(
    [
      "test",
      "--profile",
      profileArg,
      "--locked",
      "--target-dir",
      genTargetDir,
      "--bin",
      "tpui",
      "--no-run",
    ],
    genFlags,
  );

  // Stage 2: Training workload (UI --bench + TP3 wire codec & SHM benchmark)
  console.log("\n=== [2/4] Running PGO training workloads (UI --bench + TP3 wire codec) ===");
  const genBin = join(genTargetDir, binDirName, "tpui");
  const trainXdg = mkdtempSync(join(tmpdir(), "tpui-pgo-train-xdg-"));
  try {
    const trainEnv = {
      ...process.env,
      LLVM_PROFILE_FILE: join(profDir, "tpui-%p-%m.profraw"),
      XDG_CONFIG_HOME: trainXdg,
      XDG_DATA_HOME: trainXdg,
      XDG_CACHE_HOME: trainXdg,
      XDG_STATE_HOME: trainXdg,
    };
    execFileSync(genBin, ["--bench"], { env: trainEnv, stdio: "inherit" });
    execFileSync(
      "cargo",
      [
        "test",
        "--profile",
        profileArg,
        "--locked",
        "--target-dir",
        genTargetDir,
        "--bin",
        "tpui",
        "--",
        "turbopaseo::tests::tp3_cross_language_fixture_roundtrip_and_benchmark",
        "turbopaseo::tests::cross_language_fixture_roundtrip_and_benchmark",
        "daemon_socket::tests::shm_spsc_ring_roundtrips_and_wraps_cleanly",
        "daemon_socket::tests::io_uring_eventfd_poll_wakes_immediately",
      ],
      { cwd: tpuiDir, env: trainEnv, stdio: "inherit" },
    );
  } finally {
    rmSync(trainXdg, { recursive: true, force: true });
  }

  // Stage 3: Merge LLVM profile data
  console.log("\n=== [3/4] Merging LLVM profile data ===");
  const rawFiles = readdirSync(profDir)
    .filter((f) => f.endsWith(".profraw"))
    .map((f) => join(profDir, f));
  if (rawFiles.length === 0) {
    throw new Error(`No .profraw files generated in ${profDir}`);
  }
  execFileSync(llvmProfdata, ["merge", "-o", mergedProf, ...rawFiles], { stdio: "inherit" });
  console.log(`Merged ${rawFiles.length} profile files -> ${mergedProf}`);

  // Stage 4: Final PGO-optimized build
  console.log("\n=== [4/4] Building final PGO-optimized tpui ===");
  const useFlags = `-Cprofile-use=${mergedProf} -Cllvm-args=-pgo-warn-missing-function -Ctarget-cpu=native`;
  runCargo(
    ["build", "--profile", profileArg, "--locked", "--target-dir", targetDir, "--bin", "tpui"],
    useFlags,
  );
  const pgoBin = join(targetDir, binDirName, "tpui");
  console.log(`\nBuilt PGO-optimized binary: ${pgoBin}`);

  if (macosApp && process.platform === "darwin") {
    console.log("\n=== Building PGO-optimized macOS TurboPaseo.app bundle ===");
    const existing = process.env.RUSTFLAGS ? `${process.env.RUSTFLAGS} ` : "";
    execFileSync("bash", [join(tpuiDir, "macos", "build.sh")], {
      cwd: tpuiDir,
      env: {
        ...process.env,
        CARGO_TARGET_DIR: targetDir,
        TPUI_PROFILE: profileArg,
        RUSTFLAGS: `${existing}${useFlags}`.trim(),
      },
      stdio: "inherit",
    });
  }

  if (compareMode) {
    console.log("\n=== Alternating A/B Benchmark (Baseline vs PGO) ===");
    runBenchAndDigest(baseBin, "BASE-1");
    runBenchAndDigest(pgoBin, "PGO -1");
    runBenchAndDigest(baseBin, "BASE-2");
    runBenchAndDigest(pgoBin, "PGO -2");
  }
} finally {
  if (!keepProf) {
    rmSync(profDir, { recursive: true, force: true });
    rmSync(mergedProf, { force: true });
  }
}
