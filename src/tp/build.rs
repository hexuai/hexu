fn main() {
    println!("cargo:rerun-if-env-changed=TP_DARWIN_STUBS_SHA256");
    println!("cargo:rerun-if-changed=../../tp/VERSION");
    println!("cargo:rerun-if-env-changed=TP_RELEASE_TAG");
    let version = include_str!("../../tp/VERSION").trim();
    let tag = std::env::var("TP_RELEASE_TAG").unwrap_or_default();
    let base = format!("tp-v{version}");
    let matches = tag.strip_prefix(&base).is_some_and(|suffix| {
        suffix.is_empty()
            || suffix.strip_prefix('-').is_some_and(|n| {
                !n.is_empty() && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit())
            })
    });
    println!(
        "cargo:rustc-env=TP_VERSION={}",
        if matches { &tag } else { version }
    );
    for path in [
        "../tpui/standard-paseo.ts",
        "../../native/tpui/standard-paseo.ts",
    ] {
        if let Ok(source) = std::fs::read_to_string(path) {
            println!("cargo:rerun-if-changed={path}");
            let text = source.split_once('`').unwrap().1.split_once('`').unwrap().0;
            println!(
                "cargo:rustc-env=TP_STANDARD_NOTICE={}",
                text.replace('\r', "").replace('\n', "\\n")
            );
            return;
        }
    }
    panic!("missing TPUI Standard Paseo notice");
}
