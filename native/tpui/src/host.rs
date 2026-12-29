//! The computer outside the package that tpui runs from.
//!
//! A Flatpak has its own `/usr`, `/etc`, process table and folders for settings. Programs of the
//! computer are started there with `flatpak-spawn --host`, and its files show up in `/run/host`.
//! An AppImage shares all of that, but runs from a mount that lasts as long as the process.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

/// What Flatpak says about this sandbox, or `None` outside of one.
static FLATPAK: LazyLock<Option<String>> = LazyLock::new(|| {
    cfg!(target_os = "linux").then(|| std::fs::read_to_string("/.flatpak-info").ok()).flatten()
});

fn instance_value(info: &str, key: &str) -> Option<String> {
    let instance = info.split("[Instance]").nth(1)?.split("\n[").next()?;
    let value = instance.lines().find_map(|line| line.strip_prefix(key)?.strip_prefix('='))?;
    Some(value.to_owned())
}

pub fn is_flatpak() -> bool {
    FLATPAK.is_some()
}

/// The name of the desktop entry, which desktops also look up the icon and settings by.
pub fn app_id() -> String {
    std::env::var("FLATPAK_ID").ok().filter(|_| is_flatpak()).unwrap_or_else(|| "tpui".to_owned())
}

/// Tells running windows apart. Every Flatpak counts its processes from 1.
pub fn instance() -> u32 {
    let sandbox = FLATPAK.as_deref().and_then(|info| instance_value(info, "instance-id")?.parse().ok());
    sandbox.unwrap_or_else(std::process::id)
}

/// The AppImage that this process runs from.
pub fn appimage() -> Option<PathBuf> {
    let file = PathBuf::from(std::env::var_os("APPIMAGE")?);
    // Programs started by another AppImage inherit its variables.
    let mount = PathBuf::from(std::env::var_os("APPDIR")?);
    let inside = mount.is_absolute() && std::env::current_exe().ok()?.starts_with(mount);
    (inside && file.is_absolute()).then_some(file)
}

/// `program` of the computer, with `envs` set for it. They show up in its process list.
pub fn command(program: impl AsRef<OsStr>, envs: &[(&str, &str)]) -> Command {
    if !is_flatpak() {
        let mut command = Command::new(program);
        command.envs(envs.iter().copied());
        return command;
    }
    let mut command = Command::new("flatpak-spawn");
    // Without `--watch-bus` the program outlives this command.
    command.args(["--host", "--watch-bus"]);
    command.args(envs.iter().map(|(name, value)| format!("--env={name}={value}")));
    command.arg(program);
    command
}

/// Runs another tpui on the computer itself, from a Flatpak.
pub fn tpui() -> Option<Command> {
    let files = instance_value(FLATPAK.as_deref()?, "app-path")?;
    Some(command(Path::new(&files).join("bin/tpui"), &[]))
}

/// Lets an app that the Finder started, which gets only the folders of the system, find programs
/// of Homebrew. Call it before there are other threads.
#[cfg(target_os = "macos")]
pub fn add_homebrew_to_path() {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut folders: Vec<PathBuf> = std::env::split_paths(&path).collect();
    for folder in ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from) {
        if !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    if let Ok(path) = std::env::join_paths(folders) {
        // SAFETY: nothing else reads or writes the environment yet.
        unsafe { std::env::set_var("PATH", path) };
    }
}

/// The folders with programs. The search path inside a Flatpak names those of the sandbox.
fn program_folders() -> Vec<PathBuf> {
    if !is_flatpak() {
        return std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    }
    let own = std::env::home_dir().unwrap_or_default().join(".local/bin");
    vec![own, "/usr/local/bin".into(), "/usr/bin".into(), "/snap/bin".into()]
}

/// Where the computer's file `path` is for this process.
pub fn path(path: &Path) -> PathBuf {
    let hidden = ["/usr", "/etc"].iter().any(|root| path.starts_with(root));
    match path.strip_prefix("/") {
        Ok(rest) if hidden && is_flatpak() => Path::new("/run/host").join(rest),
        _ => path.to_owned(),
    }
}

/// Whether the computer has the program at `program`.
pub fn has(program: &Path) -> bool {
    // A link to an absolute path in `/usr` leads nowhere from inside a Flatpak.
    let found = path(program);
    found.is_file() || is_flatpak() && found.is_symlink()
}

/// The program that the computer runs for `name`.
pub fn find(name: &str) -> Option<PathBuf> {
    program_folders().into_iter().map(|folder| folder.join(name)).find(|program| has(program))
}

/// The folder that `name`, such as `XDG_DATA_HOME`, sets for the programs of the computer. Flatpak
/// points the variable itself at a folder of tpui.
pub fn folder(name: &str) -> Option<PathBuf> {
    let set = if is_flatpak() { std::env::var_os(format!("HOST_{name}")) } else { std::env::var_os(name) };
    set.map(PathBuf::from).filter(|folder| folder.is_absolute())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sandbox_is_read_from_its_instance_section() {
        let info = "[Application]\nname=x\napp-path=/wrong\n\n[Instance]\ninstance-id=610864202\n\
                    app-path=/var/lib/flatpak/app/x/files\n\n[Environment]\ninstance-id=1\n";
        assert_eq!(instance_value(info, "instance-id").as_deref(), Some("610864202"));
        assert_eq!(instance_value(info, "app-path").as_deref(), Some("/var/lib/flatpak/app/x/files"));
        assert_eq!(instance_value(info, "app"), None);
        assert_eq!(instance_value("[Application]\ninstance-id=1\n", "instance-id"), None);
    }

    #[cfg(unix)]
    #[test]
    fn programs_are_found_and_get_their_variables() {
        let sh = find("sh").expect("sh");
        assert!(has(&sh));
        assert_eq!(find("no-such-program-of-tpui"), None);
        let out = command(sh, &[("TPUI_TEST", "a b")]).args(["-c", "printf %s \"$TPUI_TEST\""]).output();
        assert_eq!(out.expect("ran").stdout, b"a b");
    }
}
