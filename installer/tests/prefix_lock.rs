//! The installer and the `hexu` commands it runs take the same lock, `opt/.hexu.lock`.
mod common;

use common::{MockGitHub, compile_program};
use hexu_installer::net::{self, CLI_REPO, SERVER_REPO, UI_REPO};
use serde_json::Value;
use std::{
    env, fs,
    path::Path,
    process::{Command, Stdio},
};

/// One program that stands for `hexu`, `hexu-ui` and `hexu-server`. It logs whether the lock was
/// free or held at each call, and `plugins sync` fails on a held lock, as in `hexu`.
const FAKE: &str = r##"
use std::{env, fs, io::Write, path::{Path, PathBuf}, process};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let first = args.first().map(String::as_str).unwrap_or("");
    let lock = PathBuf::from(env::var_os("HEXU_PREFIX").unwrap()).join("opt").join(".hexu.lock");
    let lock = fs::OpenOptions::new().read(true).write(true).open(lock).unwrap();
    let state = match lock.try_lock() {
        Ok(()) => "free",
        Err(fs::TryLockError::WouldBlock) => "held",
        Err(fs::TryLockError::Error(err)) => panic!("{err}"),
    };
    let log = env::var_os("HEXU_FAKE_LOG").unwrap();
    let mut log = fs::OpenOptions::new().create(true).append(true).open(log).unwrap();
    writeln!(log, "{state} {}", args.join(" ")).unwrap();

    if first == "--version" {
        println!("fake 0.24.0");
    } else if let Some(dir) = first.strip_prefix("--unpack=") {
        let dir = Path::new(dir);
        let plugin = dir.join("plugins").join("demo");
        fs::create_dir_all(&plugin).unwrap();
        fs::write(plugin.join("paseo-plugin.json"), r#"{"id":"demo"}"#).unwrap();
        fs::write(plugin.join("index.server.ts"), "export {};").unwrap();
        let server = format!("hexu-server{}", env::consts::EXE_SUFFIX);
        fs::copy(env::current_exe().unwrap(), dir.join(server)).unwrap();
        fs::write(dir.join("package.json"), r#"{"version":"0.24.0"}"#).unwrap();
    } else if first == "plugins" && state == "held" {
        eprintln!("locked");
        process::exit(1);
    }
}
"##;

/// Installs into `root` with `cli` as `hexu`, or the stand-in. Returns the log of the stand-in.
fn install(root: &Path, cli: Option<Vec<u8>>) -> String {
    let fake = compile_program(root, FAKE);
    let cli_asset = net::hexu_asset();
    let [server_asset, _] = net::daemon_asset_candidates();
    let mut assets: Vec<(&str, &str, &str, &[u8])> = vec![
        (
            CLI_REPO,
            "hexu-v1.1.13",
            &cli_asset,
            cli.as_deref().unwrap_or(&fake),
        ),
        (SERVER_REPO, "hexu-server-v0.24.0-1", &server_asset, &fake),
    ];
    if let Some((ui_asset, _)) = net::ui_asset() {
        assets.push((UI_REPO, "hexu-ui-v1.2.0", ui_asset, &fake));
    }
    let server = MockGitHub::serving(&assets);
    let log = root.join("calls.log");
    let out = Command::new(env!("CARGO_BIN_EXE_hexu-installer"))
        .args(["--yes", "--headless", "--no-launch"])
        .stdin(Stdio::null())
        .env("HEXU_GITHUB", server.base_url())
        .env("HEXU_PREFIX", root.join("prefix"))
        .env("PASEO_HOME", root.join("server-home"))
        .env("HOME", root)
        .env("USERPROFILE", root)
        .env("APPDATA", root.join("appdata"))
        .env("HEXU_FAKE_LOG", &log)
        .env("HEXU_INSTALLER_NO_SYSTEM", "1")
        // With it, `PASEO_HOME` would not choose the home.
        .env_remove("HEXU_HOME")
        .env_remove("HEXU_INSTALLER_API_BASE")
        .env_remove("XDG_CONFIG_HOME")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "stdout: {}\nstderr: {stderr}",
        String::from_utf8_lossy(&out.stdout)
    );
    // A failed `hexu` command is only a warning.
    assert!(!stderr.contains("warning:"), "{stderr}");
    fs::read_to_string(log).unwrap()
}

#[test]
fn holds_the_lock_while_it_changes_files_and_releases_it_for_hexu_commands() {
    let tmp = tempfile::tempdir().unwrap();
    let calls = install(tmp.path(), None);
    let (setup, seeding): (Vec<_>, Vec<_>) = calls
        .lines()
        .partition(|call| call.contains(" --version") || call.contains(" --unpack="));
    assert!(setup.len() >= 3, "{calls}");
    assert!(
        setup.iter().all(|call| call.starts_with("held ")),
        "{calls}"
    );
    assert_eq!(seeding.len(), 2, "{calls}");
    assert!(
        seeding[0].starts_with("free plugins sync --home "),
        "{calls}"
    );
    assert_eq!(seeding[1], "free skills install --all", "{calls}");
}

#[test]
#[ignore = "needs HEXU_TEST_CLI, the path of a released hexu CLI"]
fn a_released_hexu_seeds_the_bundled_plugins() {
    let cli = env::var_os("HEXU_TEST_CLI").expect("HEXU_TEST_CLI is not set");
    let tmp = tempfile::tempdir().unwrap();
    install(tmp.path(), Some(fs::read(cli).unwrap()));
    let home = tmp.path().join("server-home");
    assert!(home.join("plugins/demo/index.server.ts").is_file());
    let config: Value =
        serde_json::from_slice(&fs::read(home.join("config.json")).unwrap()).unwrap();
    assert_eq!(config["plugins"]["demo"]["source"], "directory", "{config}");
}
