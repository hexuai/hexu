use std::{env, path::PathBuf};

/// Where `make tpui-ghostty` puts the library.
fn built_here() -> Option<PathBuf> {
    let prefix = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR")?).join("../../builds/ghostty-vt");
    prefix.join("lib/libghostty-vt.a").exists().then_some(prefix)
}

fn main() {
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
