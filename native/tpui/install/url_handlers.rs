#[cfg(windows)]
use std::io;
use std::{path::Path, process::Command};

#[cfg(target_os = "linux")]
pub fn register(applications: &Path) {
    let _ = Command::new("/bin/sh")
        .args(["-c", include_str!("register-linux.sh"), "tpui-register"])
        .arg(applications)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(windows)]
pub fn register(executable: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;

    let system_root =
        std::env::var_os("SystemRoot").ok_or_else(|| io::Error::other("SystemRoot is missing"))?;
    let output = Command::new(
        Path::new(&system_root).join("System32/WindowsPowerShell/v1.0/powershell.exe"),
    )
    .creation_flags(0x08000000) // CREATE_NO_WINDOW
    .args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        include_str!("register-windows.ps1"),
    ])
    .env("TPUI_APP", executable)
    .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "Could not register TurboPaseo URLs: {}",
            String::from_utf8_lossy(&output.stderr).trim(),
        )));
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn self_install_url_registration_preserves_existing_handlers() {
        let script = r#"
refresh_database() { printf 'refresh %s\n' "$1"; }
mock_mime() {
    if [ "$1" = query ]; then
        case "$3" in
            x-scheme-handler/paseo) printf '%s\n' "$PASEO_TEST_HANDLER"; return "$PASEO_TEST_STATUS" ;;
            x-scheme-handler/tp) printf 'other.desktop\n' ;;
        esac
    else
        printf '%s %s\n' "$2" "$3"
    fi
}
"#;
        for (handler, status, expected) in [
            ("", "0", true),
            ("turbopaseo.desktop", "0", true),
            ("paseo.desktop", "0", false),
            ("", "1", false),
        ] {
            let output = Command::new("/bin/sh")
                .args([
                    "-c",
                    &format!(
                        "{script}\n{}",
                        include_str!("register-linux.sh")
                            .replace("update-desktop-database", "refresh_database")
                            .replace("xdg-mime", "mock_mime")
                    ),
                    "test",
                    "/fake/apps",
                ])
                .env("PASEO_TEST_HANDLER", handler)
                .env("PASEO_TEST_STATUS", status)
                .output()
                .unwrap();
            assert!(output.status.success());
            let output = String::from_utf8(output.stdout).unwrap();
            let mut expected_output =
                "refresh /fake/apps\nturbopaseo.desktop x-scheme-handler/turbopaseo\n".to_owned();
            if expected {
                expected_output.push_str("turbopaseo.desktop x-scheme-handler/paseo\n");
            }
            assert_eq!(output, expected_output);
        }
    }
}
