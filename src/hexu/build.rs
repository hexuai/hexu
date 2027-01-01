use flate2::{Compression, write::DeflateEncoder};
use std::{env, io::Write as _, path::PathBuf};

fn pack_commands() {
    println!("cargo:rerun-if-changed=src/commands.json");
    let raw = std::fs::read("src/commands.json").expect("src/commands.json is readable");
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
    enc.write_all(&raw).expect("commands.json deflate succeeds");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    std::fs::write(out.join("commands.json.deflate"), enc.finish().expect("deflate finish"))
        .expect("OUT_DIR commands.json.deflate is writable");
}

fn main() {
    pack_commands();
    println!("cargo:rerun-if-env-changed=HEXU_DARWIN_STUBS_SHA256");
    println!("cargo:rerun-if-changed=../../hexu/VERSION");
    println!("cargo:rerun-if-env-changed=HEXU_RELEASE_TAG");
    let version = include_str!("../../hexu/VERSION").trim();
    let tag = std::env::var("HEXU_RELEASE_TAG").unwrap_or_default();
    let base = format!("hexu-v{version}");
    let matches = tag.strip_prefix(&base).is_some_and(|suffix| {
        suffix.is_empty()
            || suffix.strip_prefix('-').is_some_and(|n| {
                !n.is_empty() && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit())
            })
    });
    println!(
        "cargo:rustc-env=HEXU_VERSION={}",
        if matches { &tag } else { version }
    );
    for path in [
        "../hexu-ui/standard-paseo.ts",
        "../../native/hexu-ui/standard-paseo.ts",
    ] {
        if let Ok(source) = std::fs::read_to_string(path) {
            println!("cargo:rerun-if-changed={path}");
            let text = source.split_once('`').unwrap().1.split_once('`').unwrap().0;
            println!(
                "cargo:rustc-env=HEXU_STANDARD_NOTICE={}",
                text.replace('\r', "").replace('\n', "\\n")
            );
            return;
        }
    }
    panic!("missing hexu Standard Paseo notice");
}
