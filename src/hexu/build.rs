use flate2::{Compression, write::DeflateEncoder};
use std::{
    env, fs,
    io::Write as _,
    path::{Path, PathBuf},
    process::Command,
};

#[allow(dead_code)]
#[path = "../../native/hexu-ui/windows/resource.rs"]
mod win_resource;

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

    let root = Path::new("../../paseo/skills");
    let mut files = Vec::new();
    if root.is_dir() {
        println!("cargo:rerun-if-changed={}", root.display());
        for entry in fs::read_dir(root).expect("read Paseo skills") {
            let entry = entry.expect("read Paseo skill");
            let name = entry.file_name();
            let name = name.to_str().expect("UTF-8 skill name");
            if (matches!(name, "hexu" | "paseo") || name.starts_with("paseo-"))
                && entry.file_type().expect("read Paseo skill type").is_dir()
                && entry.path().join("SKILL.md").is_file()
            {
                collect(root, &entry.path(), &mut files);
            }
        }
    } else {
        println!("cargo:rerun-if-changed=../../paseo");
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

fn embed_installer_windows_resources(version: &str) {
    println!("cargo:rerun-if-changed=../../native/hexu-ui/windows/resource.rs");
    for size in win_resource::ICON_SIZES {
        println!(
            "cargo:rerun-if-changed=../../native/hexu-ui/assets/icons/{size}x{size}/hexu.png"
        );
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest_dir =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let icon_files: Vec<Vec<u8>> = win_resource::ICON_SIZES
        .iter()
        .map(|size| {
            let path = manifest_dir.join(format!(
                "../../native/hexu-ui/assets/icons/{size}x{size}/hexu.png"
            ));
            fs::read(&path)
                .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()))
        })
        .collect();
    let icon_slices: Vec<&[u8]> = icon_files.iter().map(Vec::as_slice).collect();
    let meta = win_resource::VersionMeta {
        version,
        company_name: "hexu",
        product_name: "hexu",
        file_description: "hexu Installer",
        internal_name: "hexu-installer",
        original_filename: "hexu-installer-windows-x64.exe",
    };
    let res = win_resource::build_res(&icon_slices, &meta)
        .expect("Windows installer resource generation should succeed");

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let res_path = out.join("hexu-installer.res");
    fs::write(&res_path, &res).expect("OUT_DIR is writable");

    let is_release = env::var("PROFILE").as_deref() == Ok("release");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        if is_release {
            println!("cargo:rustc-link-arg-bin=hexu-installer=/SUBSYSTEM:WINDOWS");
            println!("cargo:rustc-link-arg-bin=hexu-installer=/ENTRY:mainCRTStartup");
        }
        println!("cargo:rustc-link-arg-bin=hexu-installer=/MANIFEST:NO");
        println!(
            "cargo:rustc-link-arg-bin=hexu-installer={}",
            res_path.display()
        );
        return;
    }

    if is_release {
        println!("cargo:rustc-link-arg-bin=hexu-installer=-mwindows");
    }
    let obj_path = out.join("hexu-installer-res.o");
    for tool in ["windres", "llvm-windres", "x86_64-w64-mingw32-windres"] {
        let status = Command::new(tool)
            .args(["-i"])
            .arg(&res_path)
            .args(["-O", "coff", "-o"])
            .arg(&obj_path)
            .status();
        if status.is_ok_and(|s| s.success()) {
            println!(
                "cargo:rustc-link-arg-bin=hexu-installer={}",
                obj_path.display()
            );
            return;
        }
    }
    println!(
        "cargo:warning=could not convert Windows installer resources to COFF: install windres or llvm-windres"
    );
}

fn main() {
    pack_commands();
    pack_paseo_skills();
    println!("cargo:rerun-if-env-changed=HEXU_DARWIN_STUBS_SHA256");
    println!("cargo:rerun-if-changed=../../hexu/VERSION");
    println!("cargo:rerun-if-env-changed=HEXU_RELEASE_TAG");
    let version = include_str!("../../hexu/VERSION").trim();
    embed_installer_windows_resources(version);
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
