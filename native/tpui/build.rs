use std::{env, path::PathBuf, process::Command};

#[allow(dead_code)]
#[path = "windows/resource.rs"]
mod win_resource;

/// Where `make tpui-ghostty` puts the library.
fn built_here() -> Option<PathBuf> {
    if env::var_os("HOST") != env::var_os("TARGET") {
        return None;
    }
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

/// Embeds the multi-resolution app icon, `VS_VERSION_INFO`, and DPI/UAC manifest into `tpui.exe`.
fn embed_windows_resources() {
    println!("cargo:rerun-if-changed=windows/resource.rs");
    for size in win_resource::ICON_SIZES {
        println!("cargo:rerun-if-changed=assets/icons/{size}x{size}/tpui.png");
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let icon_files: Vec<Vec<u8>> = win_resource::ICON_SIZES
        .iter()
        .map(|size| {
            let path = manifest_dir.join(format!("assets/icons/{size}x{size}/tpui.png"));
            std::fs::read(&path).unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()))
        })
        .collect();
    let icon_slices: Vec<&[u8]> = icon_files.iter().map(Vec::as_slice).collect();
    let version = env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION");
    let res = win_resource::build_res(&icon_slices, &win_resource::VersionMeta::tpui(&version))
        .expect("Windows resource generation should succeed");

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let res_path = out.join("tpui.res");
    std::fs::write(&res_path, &res).expect("OUT_DIR is writable");

    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // Disable link.exe's automatic manifest so it does not collide with RT_MANIFEST (ID 1).
        println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
        return;
    }

    let obj_path = out.join("tpui-res.o");
    let tools = ["windres", "llvm-windres", "x86_64-w64-mingw32-windres"];
    for tool in tools {
        let status = Command::new(tool)
            .args(["-i"])
            .arg(&res_path)
            .args(["-O", "coff", "-o"])
            .arg(&obj_path)
            .status();
        if status.is_ok_and(|s| s.success()) {
            println!("cargo:rustc-link-arg-bins={}", obj_path.display());
            return;
        }
    }
    println!("cargo:warning=could not convert Windows resources to COFF: install windres or llvm-windres");
}

fn pack_manager() {
    println!("cargo:rerun-if-changed=manager-files.txt");
    let mut files = String::from("&[\n");
    for name in include_str!("manager-files.txt").lines() {
        let source = format!("../../plugins/paseo-manager/{name}");
        println!("cargo:rerun-if-changed={source}");
        files.push_str(&format!(
            "({name:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/\", {source:?})) as &[u8]),\n"
        ));
    }
    files.push(']');
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("manager.rs"), files).unwrap();
}

fn main() {
    pack_manager();
    pack_files();
    hide_console();
    embed_windows_resources();
    println!("cargo:rustc-env=TPUI_REVISION={}", revision());
    println!("cargo:rustc-check-cfg=cfg(tpui_ghostty)");
    println!("cargo:rerun-if-env-changed=TPUI_GHOSTTY_PREFIX");
    println!("cargo:rerun-if-changed=../ghostty/tpui.c");
    println!("cargo:rerun-if-changed=src/processes/macos_inspect.c");
    println!("cargo:rerun-if-changed=src/audio_mute_windows.c");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-env-changed=TP_DARWIN_STUBS_SHA256");
        cc::Build::new()
            .file("src/processes/macos_inspect.c")
            .compile("tpui_macos_inspect");
        println!("cargo:rustc-link-lib=framework=IOKit");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        cc::Build::new()
            .file("src/audio_mute_windows.c")
            .compile("tpui_windows_audio_mute");
        println!("cargo:rustc-link-lib=dylib=ole32");
    }
    println!("cargo:rerun-if-changed=src/glibc.c");
    let is_target = |key: &str, value: &str| env::var(key).as_deref() == Ok(value);
    if is_target("CARGO_CFG_TARGET_ARCH", "wasm32") {
        return;
    }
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
    let (name, archive) = terminal_library();
    if is_target("CARGO_CFG_TARGET_OS", "macos") {
        // The macOS linker may select the adjacent dylib when it searches by name.
        let archive = lib.join(archive);
        println!("cargo:rerun-if-changed={}", archive.display());
        println!("cargo:rustc-link-arg={}", archive.display());
    } else {
        println!("cargo:rustc-link-lib=static={name}");
    }
    println!("cargo:rustc-cfg=tpui_ghostty");
}
