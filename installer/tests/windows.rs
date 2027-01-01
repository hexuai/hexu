//! Runs the built installer on Windows: launchers, replacing a running program, the junction for
//! upstream Paseo and, when `HEXU_TEST_WINDOWS_SYSTEM` is set, the `Path` of the user, the Start Menu
//! shortcut and the URL handlers. Those three stay in the account that runs the test, so only set the
//! variable on a throwaway machine.
#![cfg(windows)]

mod common;

use common::{MockGitHub, compile_program};
use hexu_installer::net::{CLI_REPO, SERVER_REPO, UI_REPO};
use std::{
    env, fs,
    process::{Command, Stdio},
};

/// One program that stands for `hexu`, `hexu-ui` and `hexu-server`.
const FAKE: &str = r##"
use std::{env, fs, io::{Read, Write}, path::Path};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let first = args.first().map(String::as_str).unwrap_or("");
    if first == "--version" {
        let version = env::current_exe().unwrap().with_extension("version");
        println!("{}", fs::read_to_string(version).unwrap_or_else(|_| "fake 0.24.0".into()));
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

fn github(program: &[u8], gateway_tag: &str) -> MockGitHub {
    MockGitHub::serving(&[
        (CLI_REPO, "hexu-v1.0.0", "hexu-windows-x64.exe", program),
        (UI_REPO, "hexu-ui-v1.2.0", "hexu-ui-windows-x64.exe", program),
        (
            SERVER_REPO,
            gateway_tag,
            "hexu-server-windows-x64.exe",
            program,
        ),
    ])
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

fn isolated_setup(home: &std::path::Path, prefix: &std::path::Path, github: &MockGitHub) -> String {
    output(Command::new(env!("CARGO_BIN_EXE_hexu-installer"))
        .args(["--yes", "--headless", "--no-launch", "--dir"])
        .arg(prefix)
        .stdin(Stdio::null())
        .env("HEXU_GITHUB", github.base_url())
        .env_remove("HEXU_INSTALLER_API_BASE")
        .env("HEXU_INSTALLER_NO_SYSTEM", "1")
        .env("HEXU_FAKE_LOG", home.join("calls.log"))
        .env("PASEO_HOME", home.join("daemon"))
        .env("USERPROFILE", home))
}

#[test]
fn windows_setup_keeps_the_newer_gateway_and_its_rollback_target() {
    let tmp = tempfile::tempdir().unwrap();
    let prefix = tmp.path().join("Hexu Setup");
    let opt = prefix.join("opt/hexu");
    let active = opt.join("paseo-active");
    let settings = tmp.path().join("daemon/plugins/example/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let saved = b"{\"saved\":true}\n";
    fs::write(&settings, saved).unwrap();
    fs::create_dir_all(&active).unwrap();
    let program = compile_program(tmp.path(), FAKE);
    let gateway = active.join("hexu-server.exe");
    fs::write(&gateway, &program).unwrap();
    let gateway_tag = "hexu-server-v0.24.0-1";
    fs::write(active.join(".hexu-tag"), format!("{gateway_tag}\n")).unwrap();
    fs::write(opt.join("release"), format!("{gateway_tag}\n")).unwrap();
    fs::write(opt.join("current"), "paseo-active\n").unwrap();
    fs::write(opt.join("previous"), "paseo-previous\n").unwrap();

    let server = github(&program, "hexu-server-v0.23.3-1");
    let stdout = isolated_setup(tmp.path(), &prefix, &server);

    assert!(stdout.contains(&format!("Keeping {gateway_tag}")), "{stdout}");
    assert!(stdout.contains(&format!("hexu-server: {gateway_tag}")), "{stdout}");
    assert_eq!(fs::read_to_string(opt.join("current")).unwrap(), "paseo-active\n");
    assert_eq!(fs::read_to_string(opt.join("previous")).unwrap(), "paseo-previous\n");
    assert_eq!(fs::read_to_string(opt.join("release")).unwrap().trim(), gateway_tag);
    assert_eq!(fs::read(gateway).unwrap(), program);
    assert_eq!(fs::read(active.join("hexu-ui.exe")).unwrap(), program);
    assert_eq!(fs::read(settings).unwrap(), saved);
}

#[test]
fn windows_gateway_update_keeps_the_newer_desktop_app() {
    let tmp = tempfile::tempdir().unwrap();
    let prefix = tmp.path().join("Hexu Setup");
    let opt = prefix.join("opt/hexu");
    let active = opt.join("paseo-active");
    fs::create_dir_all(&active).unwrap();
    let program = compile_program(tmp.path(), FAKE);
    let mut desktop = program.clone();
    desktop.extend_from_slice(b"installed desktop");
    fs::write(active.join("hexu-server.exe"), &program).unwrap();
    fs::write(active.join("hexu-ui.exe"), &desktop).unwrap();
    fs::write(active.join(".hexu-tag"), "hexu-server-v1.0.4\n").unwrap();
    fs::write(active.join(".hexu-ui-tag"), "hexu-ui-v1.3.0\n").unwrap();
    fs::write(opt.join("current"), "paseo-active\n").unwrap();

    let server = github(&program, "hexu-server-v1.0.5");
    let stdout = isolated_setup(tmp.path(), &prefix, &server);
    assert!(stdout.contains("hexu-server: hexu-server-v1.0.5"), "{stdout}");
    assert!(stdout.contains("hexu-ui:     hexu-ui-v1.3.0"), "{stdout}");
    assert!(!stdout.contains("Downloading hexu-ui-"), "{stdout}");
    let current = fs::read_to_string(opt.join("current")).unwrap();
    let new_ui = opt.join(current.trim()).join("hexu-ui.exe");
    assert_eq!(fs::read(&new_ui).unwrap(), desktop);
    assert_eq!(fs::read(active.join("hexu-ui.exe")).unwrap(), desktop);
    assert_eq!(fs::read_to_string(opt.join("previous")).unwrap(), "paseo-active\n");
    let launcher = hexu_installer::fs_ops::launcher_target(&opt, &prefix.join("bin"), "hexu-ui").unwrap();
    assert_eq!(fs::canonicalize(launcher).unwrap(), fs::canonicalize(new_ui).unwrap());
}

#[test]
fn windows_setup_keeps_a_newer_cli_in_the_selected_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let prefix = tmp.path().join("Hexu Setup");
    let bin = prefix.join("bin");
    let cli = bin.join("hexu.exe");
    fs::create_dir_all(&bin).unwrap();
    let program = compile_program(tmp.path(), FAKE);
    let mut installed = program.clone();
    installed.extend_from_slice(b"installed CLI");
    fs::write(&cli, &installed).unwrap();
    fs::write(cli.with_extension("version"), "hexu-v1.1.16-2").unwrap();

    let server = github(&program, "hexu-server-v1.0.5");
    let stdout = isolated_setup(tmp.path(), &prefix, &server);
    assert!(stdout.contains("Keeping hexu-v1.1.16-2"), "{stdout}");
    assert!(stdout.contains("Installed hexu hexu-v1.1.16-2"), "{stdout}");
    assert!(stdout.contains("hexu-server: hexu-server-v1.0.5"), "{stdout}");
    assert!(stdout.contains("hexu-ui:     hexu-ui-v1.2.0"), "{stdout}");
    assert!(!stdout.contains("Downloading hexu-windows-x64.exe"), "{stdout}");
    assert_eq!(fs::read(cli).unwrap(), installed);
}

#[test]
fn a_running_program_never_lacks_its_name() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let tmp = tempfile::tempdir().unwrap();
    let (target, staged) = (tmp.path().join("app.exe"), tmp.path().join("staged.exe"));
    fs::copy(env::var_os("ComSpec").unwrap(), &target).unwrap();
    let mut running = Command::new(&target)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let done = AtomicBool::new(false);
    std::thread::scope(|s| {
        let watch = s.spawn(|| {
            let (mut looks, mut missing) = (0u32, 0u32);
            while !done.load(Ordering::Relaxed) {
                looks += 1;
                let found = target.symlink_metadata();
                missing += u32::from(found.is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound));
            }
            (looks, missing)
        });
        for n in 0..200 {
            fs::write(&staged, n.to_string()).unwrap();
            hexu_installer::fs_ops::replace_executable(&staged, &target).unwrap();
        }
        done.store(true, Ordering::Relaxed);
        let (looks, missing) = watch.join().unwrap();
        assert!(looks > 1000, "{looks} looks");
        assert_eq!(missing, 0, "of {looks} looks");
    });
    drop(running.stdin.take());
    running.wait().unwrap();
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

    let program = compile_program(tmp.path(), FAKE);
    let gateway_tag = "hexu-server-v0.24.0-1";
    let server = github(&program, gateway_tag);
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
    assert!(!bin.join("hexud.cmd").exists());
    for launcher in ["hexu-server.cmd", "hexu-ui.cmd"] {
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
    // Once more, now with two old programs that run.
    let mut newer = Command::new(bin.join("hexu.exe"))
        .arg("--wait")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    install();
    assert!(newer.try_wait().unwrap().is_none() && running.try_wait().unwrap().is_none());
    drop(newer.stdin.take());
    assert!(newer.wait().unwrap().success());
    drop(running.stdin.take());
    assert!(running.wait().unwrap().success());
    assert_eq!(
        output(Command::new(bin.join("hexu.exe")).arg("--version")).trim(),
        "fake 0.24.0"
    );

    // An update of an older version that was ended halfway has left only the old program.
    fs::rename(bin.join("hexu.exe"), bin.join("hexu.exe.old")).unwrap();
    let last = release();
    install();
    let mut programs: Vec<_> = fs::read_dir(&bin)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.contains("hexu.exe"))
        .collect();
    programs.sort();
    assert_eq!(programs, ["hexu.exe"]);

    let second = release();
    assert_ne!(first, second);
    assert_eq!(
        fs::read_to_string(opt.join("previous")).unwrap().trim(),
        last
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
