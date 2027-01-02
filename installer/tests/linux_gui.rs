//! Linux-specific GUI fallback, X11 Xvfb smoke, component toggle, and full Linux integration tests.
#![cfg(target_os = "linux")]

mod common;

use common::MockGitHub;
use hexu_installer::{
    InstallConfig, InstallOptions,
    net::{self, CLI_REPO, SERVER_REPO, UI_REPO},
    run_install_with_options,
};
use std::{
    fs,
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
};

const INSTALLER_BIN: &str = env!("CARGO_BIN_EXE_hexu-installer");

fn fake_cli() -> Vec<u8> {
    b"#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo hexu-v1.1.13; exit 0; fi\nexit 0\n".to_vec()
}

fn fake_ui() -> Vec<u8> {
    b"#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo hexu-ui 1.2.0; exit 0; fi\nexit 0\n".to_vec()
}

fn fake_server() -> Vec<u8> {
    b"#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo hexu-server 0.24.0; exit 0; fi\nexit 1\n".to_vec()
}

#[test]
fn falls_back_seamlessly_to_headless_when_display_is_missing_or_unreachable() {
    let tmp = tempfile::tempdir().unwrap();

    // 1. Neither WAYLAND_DISPLAY nor DISPLAY set -> falls back to headless (exits 2 on non-TTY without --yes).
    let no_display = Command::new(INSTALLER_BIN)
        .stdin(Stdio::null())
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY")
        .env("HOME", tmp.path())
        .output()
        .unwrap();
    assert_eq!(no_display.status.code(), Some(2), "{no_display:?}");
    assert!(
        String::from_utf8_lossy(&no_display.stderr).contains("--yes"),
        "{}",
        String::from_utf8_lossy(&no_display.stderr)
    );

    // 2. Bogus WAYLAND_DISPLAY and DISPLAY -> fails to open GUI cleanly and falls back to headless with zero crash.
    let bad_display = Command::new(INSTALLER_BIN)
        .stdin(Stdio::null())
        .env("WAYLAND_DISPLAY", "nonexistent-wayland-socket-99999")
        .env("XDG_RUNTIME_DIR", tmp.path())
        .env("DISPLAY", ":99999")
        .env("HOME", tmp.path())
        .output()
        .unwrap();
    assert_eq!(bad_display.status.code(), Some(2), "{bad_display:?}");
    assert!(
        String::from_utf8_lossy(&bad_display.stderr).contains("--yes"),
        "{}",
        String::from_utf8_lossy(&bad_display.stderr)
    );
}

#[test]
fn installs_full_linux_integration_into_isolated_home() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let data_home = home.join(".local/share");
    let config_home = home.join(".config");
    let prefix = home.join(".local");
    fs::create_dir_all(&home).unwrap();

    let cli_asset = net::hexu_asset();
    let [server_asset, _] = net::daemon_asset_candidates();
    let cli = fake_cli();
    let ui = fake_ui();
    let server_bin = fake_server();
    let mut assets: Vec<(&str, &str, &str, &[u8])> = vec![
        (CLI_REPO, "hexu-v1.1.13", &cli_asset, &cli),
        (SERVER_REPO, "hexu-server-v0.24.0-1", &server_asset, &server_bin),
    ];
    if let Some((ui_asset, _)) = net::ui_asset() {
        assets.push((UI_REPO, "hexu-ui-v1.2.0", ui_asset, &ui));
    }
    let server = MockGitHub::serving(&assets);

    let out = Command::new(INSTALLER_BIN)
        .args(["--yes", "--no-launch", "--dir"])
        .arg(&prefix)
        .stdin(Stdio::null())
        .env("HEXU_GITHUB", server.base_url())
        .env("HOME", &home)
        .env("XDG_DATA_HOME", &data_home)
        .env("XDG_CONFIG_HOME", &config_home)
        .env("XDG_RUNTIME_DIR", tmp.path().join("runtime"))
        .env("SHELL", "/bin/bash")
        .env("PATH", "/usr/bin:/bin")
        .env_remove("HEXU_INSTALLER_NO_SYSTEM")
        .env_remove("HEXU_HOME")
        .env_remove("PASEO_HOME")
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stdout:\n{stdout}\nstderr:\n{stderr}");

    // Binaries and launchers installed.
    assert!(prefix.join("bin/hexu").is_file());
    assert!(prefix.join("bin/hexu-server").symlink_metadata().is_ok());

    // Shell PATH updated cleanly.
    let profile = fs::read_to_string(home.join(".profile")).unwrap();
    assert!(profile.contains("$HOME/.local/bin"), "{profile}");
    let bashrc = fs::read_to_string(home.join(".bashrc")).unwrap();
    assert!(bashrc.contains("$HOME/.local/bin"), "{bashrc}");

    // systemd user unit installed.
    let unit_path = config_home.join("systemd/user/hexu.service");
    assert!(unit_path.is_file(), "missing {}", unit_path.display());
    let unit = fs::read_to_string(&unit_path).unwrap();
    assert!(unit.contains("ExecStart="), "{unit}");

    if net::ui_asset().is_some() {
        assert!(prefix.join("bin/hexu-ui").symlink_metadata().is_ok());
        let desktop = data_home.join("applications/hexu.desktop");
        assert!(desktop.is_file(), "missing {}", desktop.display());
        let desktop_body = fs::read_to_string(&desktop).unwrap();
        assert!(desktop_body.contains("MimeType=x-scheme-handler/hexu;"), "{desktop_body}");
        for size in [16, 32, 48, 64, 128, 256, 512, 1024] {
            let icon = data_home.join(format!("icons/hicolor/{size}x{size}/apps/hexu.png"));
            assert!(icon.is_file(), "missing icon {}", icon.display());
        }
    }
}

#[test]
fn component_toggles_skip_unchecked_optional_components() {
    let tmp = tempfile::tempdir().unwrap();
    let cli_asset = net::hexu_asset();
    let [server_asset, _] = net::daemon_asset_candidates();
    let cli = fake_cli();
    let ui = fake_ui();
    let server_bin = fake_server();
    let mut assets: Vec<(&str, &str, &str, &[u8])> = vec![
        (CLI_REPO, "hexu-v1.1.13", &cli_asset, &cli),
        (SERVER_REPO, "hexu-server-v0.24.0-1", &server_asset, &server_bin),
    ];
    if let Some((ui_asset, _)) = net::ui_asset() {
        assets.push((UI_REPO, "hexu-ui-v1.2.0", ui_asset, &ui));
    }
    let server = MockGitHub::serving(&assets);

    let prev_gh = std::env::var_os("HEXU_GITHUB");
    unsafe {
        std::env::set_var("HEXU_GITHUB", server.base_url());
    }
    let config = InstallConfig {
        prefix: tmp.path().join("prefix"),
        paseo_home: tmp.path().join("paseo"),
        skip_system_integration: true,
        timeout_secs: 10,
    };
    let options = InstallOptions {
        install_ui: false,
        install_daemon: false,
        install_integration: false,
    };
    let cancel = AtomicBool::new(false);
    let outcome = run_install_with_options(&config, options, &cancel, |_| {}).unwrap();
    unsafe {
        match prev_gh {
            Some(v) => std::env::set_var("HEXU_GITHUB", v),
            None => std::env::remove_var("HEXU_GITHUB"),
        }
    }

    assert!(outcome.hexu_exe.is_file());
    assert!(outcome.ui_exe.is_none());
    assert!(outcome.daemon_exe.is_none());
}

#[test]
#[ignore = "requires live X11 DISPLAY (run under xvfb-run -a)"]
fn x11_live_window_open_paint_and_close_smoke() {
    hexu_installer::gui_linux::x11_smoke_test().expect("X11 live window smoke test should succeed");
}
