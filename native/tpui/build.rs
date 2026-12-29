use std::{env, path::PathBuf, process::Command};

/// Where `make tpui-ghostty` puts the library.
fn built_here() -> Option<PathBuf> {
    let prefix = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR")?).join("../../builds/ghostty-vt");
    prefix.join("lib").join(terminal_library().1).exists().then_some(prefix)
}

/// The name of the static libghostty-vt for the linker, and its file.
fn terminal_library() -> (&'static str, &'static str) {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        ("ghostty-vt-static", "ghostty-vt-static.lib")
    } else {
        ("ghostty-vt", "libghostty-vt.a")
    }
}

/// What only release builds carry, from files that the Makefile names.
fn pack_files() {
    println!("cargo:rustc-check-cfg=cfg(tpui_keyboard_libraries)");
    println!("cargo:rerun-if-env-changed=TPUI_KEYBOARD_LIBRARIES");
    println!("cargo:rerun-if-env-changed=TPUI_LICENSES");
    if env::var_os("TPUI_KEYBOARD_LIBRARIES").is_some() {
        println!("cargo:rustc-cfg=tpui_keyboard_libraries");
    }
    let licenses = env::var_os("TPUI_LICENSES").map_or_else(Vec::new, |file| {
        println!("cargo:rerun-if-changed={}", file.display());
        std::fs::read(file).expect("TPUI_LICENSES names a file")
    });
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    std::fs::write(out.join("licenses.txt"), licenses).expect("OUT_DIR is writable");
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

/// A double click on a release build for Windows opens no console. The attribute for this cannot be in
/// `main.rs`, since the app of macOS includes that file.
fn hide_console() {
    let of_target = |name: &str| env::var(name).unwrap_or_default();
    if of_target("CARGO_CFG_TARGET_OS") != "windows" || of_target("PROFILE") != "release" {
        return;
    }
    let arguments: &[&str] = match of_target("CARGO_CFG_TARGET_ENV").as_str() {
        "msvc" => &["/SUBSYSTEM:WINDOWS", "/ENTRY:mainCRTStartup"],
        _ => &["-mwindows"],
    };
    for argument in arguments {
        println!("cargo:rustc-link-arg-bins={argument}");
    }
}

fn main() {
    pack_files();
    hide_console();
    println!("cargo:rustc-env=TPUI_REVISION={}", revision());
    println!("cargo:rustc-check-cfg=cfg(tpui_ghostty)");
    println!("cargo:rerun-if-env-changed=TPUI_GHOSTTY_PREFIX");
    println!("cargo:rerun-if-changed=../ghostty/tpui.c");
    println!("cargo:rerun-if-changed=src/processes/macos_inspect.c");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new()
            .file("src/processes/macos_inspect.c")
            .compile("tpui_macos_inspect");
        println!("cargo:rustc-link-lib=framework=IOKit");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
    }
    println!("cargo:rerun-if-changed=src/glibc.c");
    let is_target = |key: &str, value: &str| env::var(key).as_deref() == Ok(value);
    if is_target("CARGO_CFG_TARGET_OS", "linux") && is_target("CARGO_CFG_TARGET_ENV", "gnu") {
        // Before libghostty-vt, and without what would drop the symbol versions or call itself.
        cc::Build::new()
            .file("src/glibc.c")
            .flag("-fno-builtin")
            .flag("-fno-lto")
            .compile("tpui_glibc");
        println!("cargo:rustc-link-lib=dylib=m");
    }
    let Some(prefix) = env::var_os("TPUI_GHOSTTY_PREFIX").map(PathBuf::from).or_else(built_here) else {
        println!("cargo:warning=no terminals in this build, since libghostty-vt is missing: run `make tpui-ghostty`");
        return;
    };
    let lib = prefix.join("lib");
    cc::Build::new()
        .include(prefix.join("include"))
        .define("GHOSTTY_STATIC", None)
        .file("../ghostty/tpui.c")
        .compile("tpui_ghostty_bridge");
    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rustc-link-lib=static={}", terminal_library().0);
    println!("cargo:rustc-cfg=tpui_ghostty");
}
