use std::{env, path::PathBuf, process::Command};

/// Where `make tpui-ghostty` puts the library.
fn built_here() -> Option<PathBuf> {
    let prefix = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR")?).join("../../builds/ghostty-vt");
    prefix.join("lib/libghostty-vt.a").exists().then_some(prefix)
}

/// The commit of a release build, with `-dirty` if files differ from it. Other builds have none, so
/// that they are not built again after each commit.
fn revision() -> String {
    let git = |args: &[&str]| {
        let output = Command::new("git").args(args).output().ok().filter(|output| output.status.success())?;
        Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    println!("cargo:rerun-if-env-changed=TPUI_REVISION");
    if let Ok(revision) = env::var("TPUI_REVISION") {
        return revision;
    }
    if env::var("PROFILE").as_deref() != Ok("release") {
        return String::new();
    }
    let log = git(&["rev-parse", "--git-path", "logs/HEAD"]).filter(|path| PathBuf::from(path).exists());
    if let Some(log) = log {
        println!("cargo:rerun-if-changed={log}");
    }
    let Some(commit) = git(&["rev-parse", "HEAD"]) else { return String::new() };
    let is_dirty = git(&["status", "--porcelain", "--untracked-files=no", "--", "."]).is_none_or(|files| !files.is_empty());
    if is_dirty { format!("{commit}-dirty") } else { commit }
}

fn main() {
    println!("cargo:rustc-env=TPUI_REVISION={}", revision());
    println!("cargo:rustc-check-cfg=cfg(tpui_ghostty)");
    println!("cargo:rerun-if-env-changed=TPUI_GHOSTTY_PREFIX");
    println!("cargo:rerun-if-changed=../ghostty/tpui.c");
    let Some(prefix) = env::var_os("TPUI_GHOSTTY_PREFIX").map(PathBuf::from).or_else(built_here) else {
        println!("cargo:warning=no terminals in this build, since libghostty-vt is missing: run `make tpui-ghostty`");
        return;
    };
    let lib = prefix.join("lib");
    cc::Build::new()
        .include(prefix.join("include"))
        .file("../ghostty/tpui.c")
        .compile("tpui_ghostty_bridge");
    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rustc-link-lib=static=ghostty-vt");
    println!("cargo:rustc-cfg=tpui_ghostty");
}
