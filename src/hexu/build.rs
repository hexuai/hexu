use flate2::{Compression, write::DeflateEncoder};
use std::{
    env, fs,
    io::Write as _,
    path::{Path, PathBuf},
};

fn pack_commands() {
    println!("cargo:rerun-if-changed=src/commands.json");
    let raw = std::fs::read("src/commands.json").expect("src/commands.json is readable");
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
    enc.write_all(&raw).expect("commands.json deflate succeeds");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    std::fs::write(out.join("commands.json.deflate"), enc.finish().expect("deflate finish"))
        .expect("OUT_DIR commands.json.deflate is writable");
}

fn pack_paseo_skills() {
    fn collect(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).expect("read bundled skill directory") {
            let entry = entry.expect("read bundled skill entry");
            let kind = entry.file_type().expect("read bundled skill entry type");
            if kind.is_dir() {
                collect(root, &entry.path(), files);
            } else if kind.is_file() {
                files.push(entry.path().strip_prefix(root).unwrap().to_owned());
            }
        }
    }

    println!("cargo:rerun-if-env-changed=HEXU_PASEO_DIR");
    let root = match env::var_os("HEXU_PASEO_DIR").filter(|value| !value.is_empty()) {
        Some(dir) => PathBuf::from(dir).join("skills"),
        None => PathBuf::from("../../../hexu-paseo/skills"),
    };
    let mut files = Vec::new();
    if root.is_dir() {
        println!("cargo:rerun-if-changed={}", root.display());
        for entry in fs::read_dir(&root).expect("read Paseo skills") {
            let entry = entry.expect("read Paseo skill");
            let name = entry.file_name();
            let name = name.to_str().expect("UTF-8 skill name");
            if (matches!(name, "hexu" | "paseo") || name.starts_with("paseo-"))
                && entry.file_type().expect("read Paseo skill type").is_dir()
                && entry.path().join("SKILL.md").is_file()
            {
                collect(&root, &entry.path(), &mut files);
            }
        }
    } else if let Some(parent) = root.parent() {
        if parent.exists() {
            println!("cargo:rerun-if-changed={}", parent.display());
        } else {
            println!("cargo:rerun-if-changed={}", root.display());
        }
    }
    files.sort();
    let mut source = String::from("&[\n");
    for file in files {
        let path = root
            .join(&file)
            .canonicalize()
            .expect("resolve embedded skill file");
        let key = file
            .iter()
            .map(|part| part.to_str().unwrap())
            .collect::<Vec<_>>()
            .join("/");
        source.push_str(&format!(
            "    ({key:?}, include_bytes!({:?})),\n",
            path.to_str().unwrap()
        ));
    }
    source.push_str("]\n");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    fs::write(out.join("paseo-skill-files.rs"), source).expect("write embedded skill catalog");
}

fn main() {
    pack_commands();
    pack_paseo_skills();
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
