//! Runs the built installer on Windows: launchers, replacing a running program, the junction for
//! upstream Paseo and, when `HEXU_TEST_WINDOWS_SYSTEM` is set, the `Path` of the user, the Start Menu
//! shortcut and the URL handlers. Those three stay in the account that runs the test, so only set the
//! variable on a throwaway machine.
#![cfg(windows)]

mod common;

use common::{MockGitHub, add_asset};
use hexu_installer::net::{CLI_REPO, SERVER_REPO, UI_REPO};
use serde_json::json;
use std::{
    collections::HashMap,
    env, fs,
    path::Path,
    process::{Command, Stdio},
};

/// One program that stands for `hexu`, `hexu-ui` and `hexu-server`.
const FAKE: &str = r##"
use std::{env, fs, io::{Read, Write}, path::Path};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let first = args.first().map(String::as_str).unwrap_or("");
    if first == "--version" {
        println!("fake 0.24.0");
    } else if first == "--wait" {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
    } else if let Some(dir) = first.strip_prefix("--unpack=") {
        let dir = Path::new(dir);
        fs::create_dir_all(dir).unwrap();
        fs::copy(env::current_exe().unwrap(), dir.join("hexu-server.exe")).unwrap();
        fs::write(dir.join("package.json"), r#"{"version":"0.24.0"}"#).unwrap();
    } else {
        let log = env::var_os("HEXU_FAKE_LOG").unwrap();
        let mut log = fs::OpenOptions::new().create(true).append(true).open(log).unwrap();
        writeln!(log, "{}", args.join(" ")).unwrap();
    }
}
"##;

fn fake_program(dir: &Path) -> Vec<u8> {
    let source = dir.join("fake.rs");
    let program = dir.join("fake.exe");
    fs::write(&source, FAKE).unwrap();
    let status = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .args(["--edition", "2024", "-o"])
        .arg(&program)
        .arg(&source)
        .status()
        .unwrap();
    assert!(status.success(), "could not build the fake program");
    fs::read(program).unwrap()
}

fn github(program: &[u8]) -> MockGitHub {
    let mut files = HashMap::new();
    let mut releases = HashMap::new();
    let mut latest = HashMap::new();
    for (repo, tag, asset) in [
        (CLI_REPO, "hexu-v1.0.0", "hexu-windows-x64.exe"),
        (UI_REPO, "hexu-ui-v1.2.0", "hexu-ui-windows-x64.exe"),
        (
            SERVER_REPO,
            "hexu-server-v0.24.0-1",
            "hexu-server-windows-x64.exe",
        ),
    ] {
        add_asset(&mut files, repo, tag, asset, program.to_vec());
        releases.insert(
            repo.to_owned(),
            json!([{"tag_name": tag, "draft": false, "prerelease": false, "assets": [{"name": asset}]}]),
        );
        latest.insert(repo.to_owned(), tag.to_owned());
    }
    MockGitHub::start(releases, latest, files)
}

fn output(command: &mut Command) -> String {
    let out = command.output().unwrap();
    assert!(
        out.status.success(),
        "{command:?}\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn registry(key: &str, value: &[&str]) -> String {
    output(Command::new("reg").args(["query", key]).args(value))
}

#[test]
fn installs_and_reinstalls_on_windows() {
    let system = env::var_os("HEXU_TEST_WINDOWS_SYSTEM").is_some();
    let tmp = tempfile::tempdir().unwrap();
    // A space, as in many Windows account names.
    let home = tmp.path().join("Ada Lovelace");
    let appdata = home.join("AppData").join("Roaming");
    let prefix = home.join(".local");
    let bin = prefix.join("bin");
    let opt = prefix.join("opt").join("hexu");
    let log = tmp.path().join("calls.log");
    fs::create_dir_all(&appdata).unwrap();
    fs::create_dir_all(&bin).unwrap();
    // A `paseo` of another installation stays as it is.
    fs::write(bin.join("paseo.cmd"), "@echo upstream\r\n").unwrap();

    let server = github(&fake_program(tmp.path()));
    let install = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hexu-installer"));
        command
            .args(["--yes", "--headless", "--no-launch", "--dir"])
            .arg(&prefix)
            .stdin(Stdio::null())
            .env("HEXU_GITHUB", server.base_url())
            .env("HEXU_FAKE_LOG", &log)
            .env("USERPROFILE", &home)
            .env("APPDATA", &appdata);
        for name in [
            "HEXU_HOME",
            "PASEO_HOME",
            "HEXU_PREFIX",
            "HEXU_INSTALLER_API_BASE",
        ] {
            command.env_remove(name);
        }
        if system {
            command.env_remove("HEXU_INSTALLER_NO_SYSTEM");
        } else {
            command.env("HEXU_INSTALLER_NO_SYSTEM", "1");
        }
        let out = command.output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success(),
            "stdout: {}\nstderr: {stderr}",
            String::from_utf8_lossy(&out.stdout)
        );
        // Failed system integration is only a warning, so allow no other than the one above.
        for line in stderr.lines().filter(|line| line.starts_with("warning:")) {
            assert!(line.contains("paseo.cmd"), "{stderr}");
        }
    };
    let release = || {
        fs::read_to_string(opt.join("current"))
            .unwrap()
            .trim()
            .to_owned()
    };

    install();
    let first = release();
    assert!(opt.join(&first).join("hexu-server.exe").is_file());
    for launcher in ["hexud.cmd", "hexu-ui.cmd"] {
        assert_eq!(
            output(Command::new(bin.join(launcher)).arg("--version")).trim(),
            "fake 0.24.0",
            "{launcher}"
        );
    }
    assert_eq!(
        fs::read_to_string(bin.join("paseo.cmd")).unwrap(),
        "@echo upstream\r\n"
    );

    // Windows does not allow writing over a running program, so the installer has to move it aside.
    let mut running = Command::new(bin.join("hexu.exe"))
        .arg("--wait")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    install();
    assert!(
        running.try_wait().unwrap().is_none(),
        "the old hexu stopped early"
    );
    drop(running.stdin.take());
    assert!(running.wait().unwrap().success());
    assert_eq!(
        output(Command::new(bin.join("hexu.exe")).arg("--version")).trim(),
        "fake 0.24.0"
    );

    let second = release();
    assert_ne!(first, second);
    assert_eq!(
        fs::read_to_string(opt.join("previous")).unwrap().trim(),
        first
    );
    let calls = fs::read_to_string(&log).unwrap();
    assert!(calls.contains("plugins sync --home"), "{calls}");
    assert!(calls.contains("skills install --all"), "{calls}");

    if !system {
        return;
    }
    // A new home is a folder of hexu, and a later Paseo finds it through the junction.
    let server = home.join(".hexu").join("server").join("paseo");
    let paseo = home.join(".paseo");
    assert!(fs::read_link(&server).is_err(), "{} is a link", server.display());
    assert!(fs::read_link(&paseo).is_ok(), "no junction at {}", paseo.display());
    fs::write(paseo.join("marker"), "shared").unwrap();
    assert_eq!(fs::read_to_string(server.join("marker")).unwrap(), "shared");
    assert!(calls.contains(&server.display().to_string()), "{calls}");

    let path = registry(r"HKCU\Environment", &["/v", "Path"]);
    assert_eq!(
        path.matches(&bin.display().to_string()).count(),
        1,
        "{path}"
    );

    let ui = opt.join(&second).join("hexu-ui.exe").display().to_string();
    for scheme in ["hexu", "paseo"] {
        let command = registry(
            &format!(r"HKCU\Software\Classes\{scheme}\shell\open\command"),
            &["/ve"],
        );
        assert!(
            command.contains(&format!("\"{ui}\" \"%1\"")),
            "{scheme}: {command}"
        );
    }

    let shortcut = appdata.join(r"Microsoft\Windows\Start Menu\Programs\hexu.lnk");
    assert!(shortcut.is_file(), "no shortcut at {}", shortcut.display());
    let target = output(
        Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "(New-Object -ComObject WScript.Shell).CreateShortcut($env:HEXU_LNK).TargetPath",
            ])
            .env("HEXU_LNK", &shortcut),
    );
    // The shell may spell out a short folder name, so compare from the release folder on.
    assert!(
        target.trim().ends_with(&format!(r"{second}\hexu-ui.exe")),
        "{target}"
    );
}
