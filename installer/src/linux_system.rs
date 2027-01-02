//! Linux desktop and user environment integration for `hexu-installer`.
//!
//! Handles user PATH shell configuration, Freedesktop `.desktop` entries, hicolor PNG icons,
//! `hexu://` URL scheme registration (`xdg-mime`), and `systemd --user` unit setup.

use super::fs_ops::{self, InstallerError, Result};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(target_os = "linux")]
#[path = "url_handlers.rs"]
pub mod url_handlers;

const PATH_MARKER_START: &str = "# >>> hexu installer PATH >>>";
const PATH_MARKER_END: &str = "# <<< hexu installer PATH <<<";
const SYSTEMD_MANAGED_MARKER: &str = "# Managed by hexu installer";

const EMBEDDED_ICONS: &[(u32, &[u8])] = &[
    (16, include_bytes!("../assets/icons/16x16/hexu.png")),
    (32, include_bytes!("../assets/icons/32x32/hexu.png")),
    (48, include_bytes!("../assets/icons/48x48/hexu.png")),
    (64, include_bytes!("../assets/icons/64x64/hexu.png")),
    (128, include_bytes!("../assets/icons/128x128/hexu.png")),
    (256, include_bytes!("../assets/icons/256x256/hexu.png")),
    (512, include_bytes!("../assets/icons/512x512/hexu.png")),
    (1024, include_bytes!("../assets/icons/1024x1024/hexu.png")),
];

pub fn xdg_data_home(home: &Path) -> PathBuf {
    fs_ops::env_non_empty("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".local").join("share"))
}

pub fn xdg_config_home(home: &Path) -> PathBuf {
    fs_ops::env_non_empty("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"))
}

fn normalize_posix_path(entry: &str) -> String {
    let trimmed = entry.trim().trim_matches('"').trim_matches('\'');
    if trimmed == "/" {
        return "/".to_owned();
    }
    trimmed.trim_end_matches('/').to_owned()
}

pub fn path_contains_dir(path_env: &str, bin_dir: &Path) -> bool {
    let target = normalize_posix_path(&bin_dir.to_string_lossy());
    if target.is_empty() {
        return false;
    }
    path_env
        .split(':')
        .any(|part| normalize_posix_path(part) == target)
}

fn posix_shell_quote(value: &str) -> String {
    let escaped = value.replace('\'', "'\\''");
    format!("'{escaped}'")
}

fn display_home_relative(bin_dir: &Path, home: &Path) -> Option<String> {
    let rel = bin_dir.strip_prefix(home).ok()?;
    let rel_str = rel.to_string_lossy();
    if rel_str.is_empty() {
        Some("$HOME".to_owned())
    } else if rel_str
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-'))
    {
        Some(format!("$HOME/{rel_str}"))
    } else {
        None
    }
}

pub fn format_posix_path_block(bin_dir: &Path, home: &Path) -> String {
    let expr = display_home_relative(bin_dir, home)
        .map(|s| format!("\"{s}\""))
        .unwrap_or_else(|| posix_shell_quote(&bin_dir.to_string_lossy()));
    format!(
        "{PATH_MARKER_START}\n\
case \":${{PATH}}:\" in\n\
  *:{expr}:*) ;;\n\
  *) export PATH={expr}:\"$PATH\" ;;\n\
esac\n\
{PATH_MARKER_END}\n"
    )
}

pub fn format_fish_path_block(bin_dir: &Path, home: &Path) -> String {
    let expr = display_home_relative(bin_dir, home)
        .map(|s| format!("\"{s}\""))
        .unwrap_or_else(|| posix_shell_quote(&bin_dir.to_string_lossy()));
    format!(
        "{PATH_MARKER_START}\n\
fish_add_path --path {expr}\n\
{PATH_MARKER_END}\n"
    )
}

fn strip_managed_path_block(contents: &str) -> String {
    let mut out = String::with_capacity(contents.len());
    let mut skipping = false;
    for line in contents.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed == PATH_MARKER_START {
            skipping = true;
            continue;
        }
        if skipping {
            if trimmed == PATH_MARKER_END {
                skipping = false;
            }
            continue;
        }
        out.push_str(line);
    }
    out
}

pub fn merge_posix_rc(existing: &str, bin_dir: &Path, home: &Path) -> Option<String> {
    let block = format_posix_path_block(bin_dir, home);
    if existing.contains(&block) {
        return None;
    }
    let raw = bin_dir.to_string_lossy();
    let home_rel = display_home_relative(bin_dir, home);
    let already_referenced = existing.lines().any(|line| {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || !trimmed.contains("PATH") {
            return false;
        }
        trimmed.contains(raw.as_ref())
            || home_rel.as_deref().is_some_and(|rel| trimmed.contains(rel))
    });
    if already_referenced && !existing.contains(PATH_MARKER_START) {
        return None;
    }
    let cleaned = strip_managed_path_block(existing);
    let mut next = cleaned;
    if !next.is_empty() && !next.ends_with('\n') {
        next.push('\n');
    }
    if !next.is_empty() && !next.ends_with("\n\n") {
        next.push('\n');
    }
    next.push_str(&block);
    if next == existing { None } else { Some(next) }
}

pub fn merge_fish_config(existing: &str, bin_dir: &Path, home: &Path) -> Option<String> {
    let block = format_fish_path_block(bin_dir, home);
    if existing.contains(&block) {
        return None;
    }
    let raw = bin_dir.to_string_lossy();
    let home_rel = display_home_relative(bin_dir, home);
    let already_referenced = existing.lines().any(|line| {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            return false;
        }
        (trimmed.contains("fish_add_path") || trimmed.contains("PATH"))
            && (trimmed.contains(raw.as_ref())
                || home_rel.as_deref().is_some_and(|rel| trimmed.contains(rel)))
    });
    if already_referenced && !existing.contains(PATH_MARKER_START) {
        return None;
    }
    let cleaned = strip_managed_path_block(existing);
    let mut next = cleaned;
    if !next.is_empty() && !next.ends_with('\n') {
        next.push('\n');
    }
    if !next.is_empty() && !next.ends_with("\n\n") {
        next.push('\n');
    }
    next.push_str(&block);
    if next == existing { None } else { Some(next) }
}

/// Updates user shell profile files so `bin_dir` is on `PATH` for future login and interactive
/// sessions. Returns `Ok(true)` if any shell file was modified, `Ok(false)` if already configured.
pub fn register_user_path_in_home(
    bin_dir: &Path,
    home: &Path,
    shell_env: Option<&str>,
    current_path: Option<&str>,
) -> Result<bool> {
    let shell_name = shell_env
        .and_then(|s| Path::new(s).file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("");

    let mut posix_targets = vec![home.join(".profile")];
    let bashrc = home.join(".bashrc");
    if bashrc.is_file() || shell_name == "bash" {
        posix_targets.push(bashrc);
    }
    let zshrc = home.join(".zshrc");
    if zshrc.is_file() || shell_name == "zsh" {
        posix_targets.push(zshrc);
    }

    let mut modified = false;
    for rc_path in posix_targets {
        let existing = fs::read_to_string(&rc_path).unwrap_or_default();
        if let Some(updated) = merge_posix_rc(&existing, bin_dir, home) {
            fs_ops::atomic_write(&rc_path, 0o644, |f| {
                use std::io::Write;
                f.write_all(updated.as_bytes())
            })?;
            modified = true;
        }
    }

    let fish_cfg = xdg_config_home(home).join("fish").join("config.fish");
    if fish_cfg.is_file() || shell_name == "fish" {
        let existing = fs::read_to_string(&fish_cfg).unwrap_or_default();
        if let Some(updated) = merge_fish_config(&existing, bin_dir, home) {
            fs_ops::atomic_write(&fish_cfg, 0o644, |f| {
                use std::io::Write;
                f.write_all(updated.as_bytes())
            })?;
            modified = true;
        }
    }

    if !modified && current_path.is_some_and(|p| path_contains_dir(p, bin_dir)) {
        return Ok(false);
    }
    Ok(modified)
}

pub fn register_user_path(bin_dir: &Path, skip_system: bool) -> Result<bool> {
    if cfg!(test) || skip_system {
        return Ok(false);
    }
    let home = fs_ops::user_home();
    if home.as_os_str().is_empty() {
        return Err(InstallerError::new("io", "HOME is not set"));
    }
    let shell_env = fs_ops::env_non_empty("SHELL");
    let current_path = fs_ops::env_non_empty("PATH");
    register_user_path_in_home(
        bin_dir,
        &home,
        shell_env.as_deref(),
        current_path.as_deref(),
    )
}

/// Quotes an executable path for the Freedesktop Desktop Entry `Exec` key.
pub fn quote_desktop_exec(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let escaped_pct = raw.replace('%', "%%");
    let needs_quotes = escaped_pct.is_empty()
        || escaped_pct.chars().any(|c| {
            c.is_whitespace()
                || matches!(
                    c,
                    '"' | '`'
                        | '$'
                        | '\\'
                        | '\''
                        | '>'
                        | '<'
                        | '~'
                        | '|'
                        | '&'
                        | ';'
                        | '*'
                        | '?'
                        | '#'
                        | '('
                        | ')'
                )
        });
    if !needs_quotes {
        return escaped_pct;
    }
    let mut quoted = String::with_capacity(escaped_pct.len() + 4);
    quoted.push('"');
    for ch in escaped_pct.chars() {
        if matches!(ch, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(ch);
    }
    quoted.push('"');
    quoted
}

pub fn render_desktop_entry(ui_exec: &Path) -> String {
    let exec_cmd = quote_desktop_exec(ui_exec);
    let try_exec = ui_exec.to_string_lossy();
    format!(
        "[Desktop Entry]\n\
Type=Application\n\
Name=hexu\n\
GenericName=AI Agent Workspace\n\
Comment=Fast native desktop client for coding agents\n\
Exec={exec_cmd} %u\n\
TryExec={try_exec}\n\
Icon=hexu\n\
Terminal=false\n\
Categories=Development;\n\
MimeType=x-scheme-handler/hexu;x-scheme-handler/paseo;\n\
StartupWMClass=hexu\n\
StartupNotify=true\n\
Keywords=hexu;agent;ai;coding;terminal;\n"
    )
}

pub fn install_desktop_entry_and_icons_in(ui_exec: &Path, data_home: &Path) -> Result<PathBuf> {
    let icons_root = data_home.join("icons").join("hicolor");
    for &(size, png_bytes) in EMBEDDED_ICONS {
        let icon_path = icons_root
            .join(format!("{size}x{size}"))
            .join("apps")
            .join("hexu.png");
        fs_ops::atomic_write(&icon_path, 0o644, |f| {
            use std::io::Write;
            f.write_all(png_bytes)
        })?;
    }

    let apps_dir = data_home.join("applications");
    let desktop_path = apps_dir.join("hexu.desktop");
    let desktop_body = render_desktop_entry(ui_exec);
    fs_ops::atomic_write(&desktop_path, 0o644, |f| {
        use std::io::Write;
        f.write_all(desktop_body.as_bytes())
    })?;

    #[cfg(target_os = "linux")]
    {
        let mut cache_cmd = Command::new("gtk-update-icon-cache");
        cache_cmd.args(["-q", "-t", "-f"]).arg(&icons_root);
        let _ = fs_ops::run_command(&mut cache_cmd, 5);
    }

    Ok(desktop_path)
}

pub fn install_desktop_entry_and_icons(
    ui_exec: &Path,
    skip_system: bool,
) -> Result<Option<PathBuf>> {
    if cfg!(test) || skip_system {
        return Ok(None);
    }
    let home = fs_ops::user_home();
    if home.as_os_str().is_empty() {
        return Err(InstallerError::new("io", "HOME is not set"));
    }
    let data_home = xdg_data_home(&home);
    install_desktop_entry_and_icons_in(ui_exec, &data_home).map(Some)
}

pub fn register_url_handlers(desktop_entry: Option<&Path>, skip_system: bool) -> Result<bool> {
    if cfg!(test) || skip_system {
        return Ok(false);
    }
    #[cfg(target_os = "linux")]
    {
        let Some(apps_dir) = desktop_entry.and_then(Path::parent) else {
            return Ok(false);
        };
        url_handlers::register(apps_dir);
        Ok(true)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = desktop_entry;
        Ok(false)
    }
}

fn quote_systemd_arg(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if raw.is_empty()
        || raw
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\\' | '\'' | '%'))
    {
        let escaped = raw
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%");
        format!("\"{escaped}\"")
    } else {
        raw.into_owned()
    }
}

pub fn render_systemd_user_unit(daemon_exec: &Path, prefix: &Path) -> String {
    let exec_start = quote_systemd_arg(daemon_exec);
    let prefix_env = quote_systemd_arg(prefix);
    let bin_dir = prefix.join("bin");
    let path_env = format!("{}:/usr/local/bin:/usr/bin:/bin", bin_dir.display());
    let path_quoted = quote_systemd_arg(Path::new(&path_env));
    format!(
        "{SYSTEMD_MANAGED_MARKER}\n\
[Unit]\n\
Description=hexu background service\n\
After=network-online.target\n\
Wants=network-online.target\n\
\n\
[Service]\n\
Type=simple\n\
ExecStart={exec_start}\n\
Environment=HEXU_PREFIX={prefix_env}\n\
Environment=PATH={path_quoted}\n\
Restart=on-failure\n\
RestartSec=2\n\
\n\
[Install]\n\
WantedBy=default.target\n"
    )
}

fn systemd_user_bus_available() -> bool {
    let Some(runtime) = fs_ops::env_non_empty("XDG_RUNTIME_DIR") else {
        return false;
    };
    let rt = PathBuf::from(runtime);
    rt.join("systemd").join("private").exists() || rt.join("bus").exists()
}

pub fn install_systemd_user_unit_in(
    daemon_exec: &Path,
    prefix: &Path,
    config_home: &Path,
    reload_systemd: bool,
) -> Result<Option<PathBuf>> {
    let unit_dir = config_home.join("systemd").join("user");
    let unit_path = unit_dir.join("hexu.service");
    if unit_path.is_file() {
        let existing = fs::read_to_string(&unit_path).unwrap_or_default();
        if !existing.contains(SYSTEMD_MANAGED_MARKER) {
            return Ok(Some(unit_path));
        }
    }
    let unit_body = render_systemd_user_unit(daemon_exec, prefix);
    fs_ops::atomic_write(&unit_path, 0o644, |f| {
        use std::io::Write;
        f.write_all(unit_body.as_bytes())
    })?;

    if reload_systemd && systemd_user_bus_available() {
        let mut cmd = Command::new("systemctl");
        cmd.args(["--user", "daemon-reload"]);
        let _ = fs_ops::run_command(&mut cmd, 5);
    }

    Ok(Some(unit_path))
}

pub fn install_systemd_user_unit(
    daemon_exec: &Path,
    prefix: &Path,
    skip_system: bool,
) -> Result<Option<PathBuf>> {
    if cfg!(test) || skip_system {
        return Ok(None);
    }
    let home = fs_ops::user_home();
    if home.as_os_str().is_empty() {
        return Err(InstallerError::new("io", "HOME is not set"));
    }
    let config_home = xdg_config_home(&home);
    install_systemd_user_unit_in(daemon_exec, prefix, &config_home, true)
}

/// Removes installer-managed Linux desktop entry, hicolor icons, systemd user unit, and shell PATH
/// blocks under the given home/XDG directories.
pub fn uninstall_linux_integration_in(
    home: &Path,
    data_home: &Path,
    config_home: &Path,
) -> Result<()> {
    let desktop_path = data_home.join("applications").join("hexu.desktop");
    if desktop_path.is_file() {
        let _ = fs::remove_file(&desktop_path);
    }
    let icons_root = data_home.join("icons").join("hicolor");
    for &(size, _) in EMBEDDED_ICONS {
        let icon_path = icons_root
            .join(format!("{size}x{size}"))
            .join("apps")
            .join("hexu.png");
        if icon_path.is_file() {
            let _ = fs::remove_file(&icon_path);
        }
    }
    let unit_path = config_home
        .join("systemd")
        .join("user")
        .join("hexu.service");
    if unit_path.is_file()
        && fs::read_to_string(&unit_path)
            .is_ok_and(|body| body.contains(SYSTEMD_MANAGED_MARKER))
    {
        let _ = fs::remove_file(&unit_path);
    }
    for rc_path in [
        home.join(".profile"),
        home.join(".bashrc"),
        home.join(".zshrc"),
        config_home.join("fish").join("config.fish"),
    ] {
        if let Ok(existing) = fs::read_to_string(&rc_path)
            && existing.contains(PATH_MARKER_START)
        {
            let cleaned = strip_managed_path_block(&existing);
            fs_ops::atomic_write(&rc_path, 0o644, |f| {
                use std::io::Write;
                f.write_all(cleaned.as_bytes())
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posix_rc_merge_is_idempotent_and_preserves_existing_lines() {
        let home = Path::new("/home/alex");
        let bin = Path::new("/home/alex/.local/bin");
        let initial = "export EDITOR=vim\n";
        let merged = merge_posix_rc(initial, bin, home).unwrap();
        assert!(merged.starts_with("export EDITOR=vim\n"));
        assert!(merged.contains("export PATH=\"$HOME/.local/bin\":\"$PATH\""));
        assert_eq!(merge_posix_rc(&merged, bin, home), None);

        // Already configured manually should not be duplicated.
        let manual = "export PATH=\"$HOME/.local/bin:$PATH\"\n";
        assert_eq!(merge_posix_rc(manual, bin, home), None);
    }

    #[test]
    fn fish_config_merge_is_idempotent() {
        let home = Path::new("/home/alex");
        let bin = Path::new("/home/alex/.local/bin");
        let merged = merge_fish_config("set -g fish_greeting\n", bin, home).unwrap();
        assert!(merged.contains("fish_add_path --path \"$HOME/.local/bin\""));
        assert_eq!(merge_fish_config(&merged, bin, home), None);
    }

    #[test]
    fn desktop_entry_and_icons_install_and_uninstall_cleanly() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let data = home.join(".local/share");
        let cfg = home.join(".config");
        let bin = home.join(".local/bin");
        fs::create_dir_all(&home).unwrap();

        let ui_exec = home.join("my prefix/bin/hexu-ui");
        let desktop = install_desktop_entry_and_icons_in(&ui_exec, &data).unwrap();
        assert!(desktop.is_file());
        let text = fs::read_to_string(&desktop).unwrap();
        assert!(text.contains("Name=hexu\n"));
        assert!(text.contains(&format!("Exec={} %u\n", quote_desktop_exec(&ui_exec))));
        assert_eq!(
            quote_desktop_exec(Path::new("/home/alex/my prefix/bin/hexu-ui")),
            "\"/home/alex/my prefix/bin/hexu-ui\""
        );
        assert!(text.contains("MimeType=x-scheme-handler/hexu;x-scheme-handler/paseo;\n"));
        for &(size, bytes) in EMBEDDED_ICONS {
            let icon = data.join(format!("icons/hicolor/{size}x{size}/apps/hexu.png"));
            assert_eq!(fs::read(&icon).unwrap(), bytes);
        }

        let unit = install_systemd_user_unit_in(
            &bin.join("hexu-server"),
            &home.join(".local"),
            &cfg,
            false,
        )
        .unwrap()
        .unwrap();
        assert!(unit.is_file());
        let unit_text = fs::read_to_string(&unit).unwrap();
        assert!(unit_text.contains("ExecStart="));
        assert!(unit_text.contains("HEXU_PREFIX="));

        let modified = register_user_path_in_home(&bin, &home, Some("/bin/bash"), Some("/usr/bin"))
            .unwrap();
        assert!(modified);
        assert!(fs::read_to_string(home.join(".profile")).unwrap().contains(PATH_MARKER_START));
        assert!(fs::read_to_string(home.join(".bashrc")).unwrap().contains(PATH_MARKER_START));

        // Second call is a no-op.
        let again = register_user_path_in_home(
            &bin,
            &home,
            Some("/bin/bash"),
            Some(&format!("{}:/usr/bin", bin.display())),
        )
        .unwrap();
        assert!(!again);

        uninstall_linux_integration_in(&home, &data, &cfg).unwrap();
        assert!(!desktop.exists());
        assert!(!unit.exists());
        assert!(!fs::read_to_string(home.join(".profile")).unwrap().contains(PATH_MARKER_START));
    }

    #[test]
    fn systemd_unit_does_not_overwrite_user_customized_unit() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = tmp.path().join("config");
        let unit_path = cfg.join("systemd/user/hexu.service");
        fs::create_dir_all(unit_path.parent().unwrap()).unwrap();
        let custom = "[Unit]\nDescription=custom user unit\n";
        fs::write(&unit_path, custom).unwrap();

        let result = install_systemd_user_unit_in(
            Path::new("/opt/hexu/hexu-server"),
            Path::new("/opt/hexu"),
            &cfg,
            false,
        )
        .unwrap();
        assert_eq!(result, Some(unit_path.clone()));
        assert_eq!(fs::read_to_string(&unit_path).unwrap(), custom);
    }
}
