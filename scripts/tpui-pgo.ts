#!/usr/bin/env bun
// Builds the release of tpui for what it runs most. A first build counts what runs in the session of
// tpui-session.ts and the scenes of `--bench-digest`, and the second is optimized with these counts.
// Needs what tpui-session.ts needs, and `llvm-profdata` with the LLVM version of rustc, from
// `rustup component add llvm-tools` or the system.
// usage: tpui-pgo.ts <target folder>. The result is <target folder>/release/tpui.
import { $ } from "bun";
import { cpSync, existsSync, mkdirSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";

const [folder] = Bun.argv.slice(2);
if (!folder) {
  console.error("usage: tpui-pgo.ts <target folder>");
  process.exit(2);
}
const target = resolve(folder);
const cargo = process.env.CARGO ?? "cargo";
$.cwd(join(import.meta.dir, "../native/tpui"));

const version = await $`rustc -vV`.text();
const field = (name: string) => version.match(new RegExp(`^${name}: (.*)$`, "m"))?.[1] ?? "";
const host = field("host");
const sysroot = (await $`rustc --print sysroot`.text()).trim();
const bundled = join(sysroot, "lib/rustlib", host, "bin/llvm-profdata");
const profdata = existsSync(bundled) ? bundled : Bun.which("llvm-profdata");
if (!profdata) throw new Error("llvm-profdata is missing: run `rustup component add llvm-tools`");
const [major] = field("LLVM version").split(".");
if (!(await $`${profdata} --version`.text()).includes(`version ${major}.`)) {
  throw new Error(`${profdata} is not from LLVM ${major}, which rustc uses`);
}

const work = join(target, "pgo");
const [raw, home, profile] = ["raw", "home", "tpui.profdata"].map((name) => join(work, name));
rmSync(work, { recursive: true, force: true });
for (const dir of [raw, home]) mkdirSync(dir, { recursive: true });

// With `--target`, the flags stay away from build scripts and macros.
const build = (flags: string[], args: string[], env = {}) =>
  $`${cargo} rustc --release --locked --target ${host} ${args}`.env({
    ...process.env,
    CARGO_TARGET_DIR: target,
    CARGO_ENCODED_RUSTFLAGS: flags.join("\x1f"),
    ...env,
  });
const built = join(target, host, "release/tpui");

// As a feature, `bench` would give all functions other names than in the second build. The linker of the
// system, because `zig cc` refuses the options for counting.
await build([`-Cprofile-generate=${raw}`], ["--", "--cfg", 'feature="bench"'], {
  [`CARGO_TARGET_${host.toUpperCase().replaceAll("-", "_")}_LINKER`]: "cc",
});
await $`${process.execPath} ${join(import.meta.dir, "tpui-session.ts")} ${built}`.quiet();
await $`${built} --bench-digest`.quiet().env({
  PATH: process.env.PATH ?? "",
  HOME: home,
  XDG_CONFIG_HOME: join(home, "config"),
  XDG_STATE_HOME: join(home, "state"),
  XDG_CACHE_HOME: join(home, "cache"),
  XDG_DATA_HOME: join(home, "data"),
});
await $`${profdata} merge -o ${profile} ${raw}`;
await build([`-Cprofile-use=${profile}`, "-Cllvm-args=-pgo-warn-missing-function=false"], []);

mkdirSync(join(target, "release"), { recursive: true });
cpSync(built, join(target, "release/tpui"));
