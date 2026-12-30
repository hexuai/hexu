//! Notices that the executable was replaced and restarts into the new one. `releases.rs` replaces it.

use crate::releases::Releases;
use crossbeam_channel::{Receiver, Sender};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

/// Set for the process that takes over: `update` for a new build, `restart` for the same one.
const TAKEOVER_ENV: &str = "TPUI_TAKEOVER";
/// The process that this one takes over from. Windows cannot replace a process by another one.
#[cfg(windows)]
pub(crate) const PREVIOUS_ENV: &str = "TPUI_PREVIOUS";
/// How long the previous process may take to end.
#[cfg(windows)]
const PREVIOUS_TIMEOUT: Duration = Duration::from_secs(10);

const POLL_INTERVAL: Duration = Duration::from_secs(1);
/// How long the new build may take to answer `--version`.
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
/// A restart waits until the user has not touched the window for this long.
pub const IDLE: Duration = Duration::from_secs(3);

/// Tells one build of the executable from another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    inode: u64,
    len: u64,
    modified: Option<SystemTime>,
}

impl Stamp {
    fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        #[cfg(unix)]
        let inode = std::os::unix::fs::MetadataExt::ino(&meta);
        #[cfg(not(unix))]
        let inode = 0;
        Some(Self {
            inode,
            len: meta.len(),
            modified: meta.modified().ok(),
        })
    }
}

/// Decides from what is on disk when a new build is complete.
struct Watch {
    running: Stamp,
    last: Option<Stamp>,
    /// The build that was offered or that did not start.
    settled: Stamp,
}

impl Watch {
    const fn new(running: Stamp) -> Self {
        Self {
            running,
            last: Some(running),
            settled: running,
        }
    }

    /// Takes the latest look at the file. Returns a build to try once it has stopped changing.
    fn observe(&mut self, now: Option<Stamp>) -> Option<Stamp> {
        let stable = now.filter(|_| now == self.last);
        self.last = now;
        let new = stable.filter(|stamp| *stamp != self.settled)?;
        self.settled = new;
        (new != self.running).then_some(new)
    }
}

/// Whether this process took over from another one, and whether that was for a new build.
pub fn takeover() -> Option<bool> {
    std::env::var_os(TAKEOVER_ENV).map(|reason| reason == "update")
}

/// Waits until the process that this one takes over from has ended, because it locks files of the
/// session until then. Call it before other threads start.
#[cfg(windows)]
pub fn wait_for_previous() {
    let Some(id) = std::env::var(PREVIOUS_ENV).ok().and_then(|id| id.parse().ok()) else { return };
    // SAFETY: no other thread runs yet. Programs started later would wait for an unrelated process.
    unsafe { std::env::remove_var(PREVIOUS_ENV) };
    wait_for_end(id, PREVIOUS_TIMEOUT);
}

/// Returns whether the process `id` has ended within `timeout`.
#[cfg(windows)]
fn wait_for_end(id: u32, timeout: Duration) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    // SAFETY: the handle is checked, used only here and closed once.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, id);
        if process.is_null() {
            return true;
        }
        let waited = WaitForSingleObject(process, u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1));
        CloseHandle(process);
        waited == WAIT_OBJECT_0
    }
}

/// The file this process runs, even when another one took its path since.
fn running_file() -> PathBuf {
    // In Wine this file exists too, and is Wine.
    let running = PathBuf::from("/proc/self/exe");
    if cfg!(target_os = "linux") && running.exists() {
        running
    } else {
        std::env::current_exe().unwrap_or_default()
    }
}

/// When the file of a build was written, in Unix seconds.
pub fn made_at(file: &Path) -> Option<i64> {
    let modified = std::fs::metadata(file).ok()?.modified().ok()?;
    Some(jiff::Timestamp::try_from(modified).ok()?.as_second())
}

/// When this build was made, in Unix seconds. A Flatpak does not keep the time.
pub fn built_at() -> Option<i64> {
    if crate::host::is_flatpak() { None } else { made_at(&running_file()) }
}

/// When this build was made, in local time.
pub fn build_time() -> Option<String> {
    let at = jiff::Timestamp::from_second(built_at()?).ok()?;
    let at = at.to_zoned_datetime(jiff::tz::TimeZone::system());
    Some(at.strftime("%b %-d, %Y, %H:%M").to_string())
}

/// Resolves the watch/restart path for a running executable.
/// For a `tp`-managed binary inside `.../opt/turbopaseo/<release>/<name>`, watching and restarting
/// through `.../opt/turbopaseo/current/<name>` ensures `tp update` triggers a live update and
/// launches the newly activated release instead of re-execing the old release directory.
fn watch_target(exe: &Path) -> PathBuf {
    let Some(name) = exe.file_name() else {
        return exe.to_owned();
    };
    let Some(release_dir) = exe.parent() else {
        return exe.to_owned();
    };
    let Some(opt_dir) = release_dir.parent() else {
        return exe.to_owned();
    };
    if !opt_dir.ends_with(Path::new("opt").join("turbopaseo")) {
        return exe.to_owned();
    }
    let current = opt_dir.join("current");
    if current.is_dir() {
        let candidate = current.join(name);
        if candidate.is_file() {
            return candidate;
        }
    }
    exe.to_owned()
}

/// If `target` points inside a legacy `TPUI.app` bundle that has been migrated to `TurboPaseo.app`
/// in the same folder, returns the corresponding executable inside `TurboPaseo.app`.
fn resolve_mac_bundle_exe(target: &Path) -> Option<PathBuf> {
    let exe_name = target.file_name()?;
    let macos_dir = target.parent()?;
    if macos_dir.file_name() != Some(std::ffi::OsStr::new("MacOS")) {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name() != Some(std::ffi::OsStr::new("Contents")) {
        return None;
    }
    let bundle = contents_dir.parent()?;
    if bundle.file_name() != Some(std::ffi::OsStr::new("TPUI.app")) {
        return None;
    }
    let migrated = bundle.with_file_name("TurboPaseo.app").join("Contents").join("MacOS").join(exe_name);
    migrated.is_file().then_some(migrated)
}

/// Resolves the on-disk executable for `target`, handling Windows where `opt/turbopaseo/current`
/// is a text file naming the active release folder rather than a directory symlink, and macOS
/// migrations from `TPUI.app` to `TurboPaseo.app`.
fn resolve_tp_target(target: &Path) -> PathBuf {
    if let Some(migrated) = resolve_mac_bundle_exe(target) {
        return migrated;
    }
    let Some(name) = target.file_name() else {
        return target.to_owned();
    };
    let Some(parent) = target.parent() else {
        return target.to_owned();
    };
    let opt_dir = if parent.file_name().is_some_and(|n| n == "current") {
        parent.parent()
    } else {
        parent.parent().filter(|opt| opt.ends_with(Path::new("opt").join("turbopaseo")))
    };
    let Some(opt_dir) = opt_dir else {
        return target.to_owned();
    };
    if !opt_dir.ends_with(Path::new("opt").join("turbopaseo")) {
        return target.to_owned();
    }
    let current = opt_dir.join("current");
    if current.is_dir() {
        for candidate_name in [name, std::ffi::OsStr::new("tpui"), std::ffi::OsStr::new("tpui.AppImage"), std::ffi::OsStr::new("tpui.exe")] {
            let candidate = current.join(candidate_name);
            if candidate.is_file() {
                return candidate;
            }
        }
    } else if current.is_file()
        && let Ok(rel) = std::fs::read_to_string(&current)
    {
        let rel = rel.trim();
        if !rel.is_empty() && !rel.contains(['/', '\\']) && rel != "." && rel != ".." {
            let candidate = opt_dir.join(rel).join(name);
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    target.to_owned()
}

/// Watches the executable of this process.
pub struct Updater {
    exe: PathBuf,
    ready: Receiver<()>,
    pub available: bool,
    pub releases: Option<Releases>,
    last_input: Instant,
}

impl Updater {
    /// Returns `None` where the running executable cannot be found. `download` looks for new releases.
    pub fn spawn(download: bool, ctx: &egui::Context) -> Option<Self> {
        // An AppImage runs from a mount that stays as it is, and its file is what gets replaced.
        let (exe, running) = match crate::host::appimage() {
            Some(file) => (watch_target(&file), Stamp::of(&file)?),
            None => {
                let current = std::env::current_exe().ok()?;
                (watch_target(&current), Stamp::of(&running_file())?)
            }
        };
        let (tx, ready) = crossbeam_channel::bounded(1);
        let releases = Releases::watch(download, tx.clone(), ctx);
        let (path, ctx) = (exe.clone(), ctx.clone());
        let work = move || {
            // The sandbox of a Flatpak keeps its files when the app is updated.
            #[cfg(target_os = "linux")]
            if crate::host::is_flatpak() {
                match crate::flatpak_portal::wait_for_update() {
                    Ok(()) => {
                        let _ = tx.try_send(());
                        ctx.request_repaint();
                    }
                    Err(err) => log::warn!("updates of the Flatpak go unnoticed: {err}"),
                }
                return;
            }
            watch(&path, running, &tx, &ctx);
        };
        std::thread::Builder::new().name("tpui-update".into()).spawn(work).ok()?;
        Some(Self {
            exe,
            ready,
            available: false,
            releases,
            last_input: Instant::now(),
        })
    }

    /// Call it on every frame. Returns whether an update waits and the user has paused.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        self.available |= self.ready.try_recv().is_ok();
        let busy = ctx.input(|i| {
            !i.events.is_empty() || i.pointer.any_down() || !i.raw.hovered_files.is_empty()
        });
        if busy {
            self.last_input = Instant::now();
        }
        if !self.available || egui::Popup::is_any_open(ctx) {
            return false;
        }
        let idle = self.last_input.elapsed();
        if idle < IDLE {
            ctx.request_repaint_after(IDLE - idle);
        }
        idle >= IDLE
    }

    /// Replaces this process with the executable on disk. Returns only when that failed.
    pub fn restart(&mut self, url: &str, password: Option<&str>, theme: &str) -> io::Error {
        let is_update = std::mem::take(&mut self.available);
        let reason = if is_update { "update" } else { "restart" };
        #[cfg(target_os = "linux")]
        if is_update && crate::host::is_flatpak() {
            let mut envs = std::collections::HashMap::from([("PASEO_DAEMON_URL", url), (TAKEOVER_ENV, reason)]);
            envs.extend(password.map(|password| ("PASEO_DAEMON_PASSWORD", password)));
            match crate::flatpak_portal::start_latest(&["tpui", "--theme", theme], &envs) {
                Ok(()) => std::process::exit(0),
                Err(err) => return io::Error::other(err),
            }
        }
        let target = resolve_tp_target(&self.exe);
        let mut command = restart_command(&target, url, password, theme, reason);
        #[cfg(unix)]
        return std::os::unix::process::CommandExt::exec(&mut command);
        #[cfg(windows)]
        match command.env(PREVIOUS_ENV, std::process::id().to_string()).spawn() {
            Ok(_) => std::process::exit(0),
            Err(err) => err,
        }
    }
}

pub(crate) fn restart_command(
    exe: &Path,
    url: &str,
    password: Option<&str>,
    theme: &str,
    reason: &str,
) -> Command {
    let mut command = Command::new(exe);
    crate::host::clear_appimage_env(&mut command);
    command
        .args(["--theme", theme])
        .env("PASEO_DAEMON_URL", url)
        .env(TAKEOVER_ENV, reason);
    match password {
        Some(password) => command.env("PASEO_DAEMON_PASSWORD", password),
        None => command.env_remove("PASEO_DAEMON_PASSWORD"),
    };
    command
}

fn watch(exe: &Path, running: Stamp, ready: &Sender<()>, ctx: &egui::Context) {
    crate::perf::make_thread_idle();
    let mut watch = Watch::new(running);
    loop {
        std::thread::sleep(POLL_INTERVAL);
        let target = resolve_tp_target(exe);
        if watch.observe(Stamp::of(&target)).is_none() {
            continue;
        }
        match probe(&target) {
            Ok(()) => {
                if let Err(crossbeam_channel::TrySendError::Disconnected(())) = ready.try_send(()) {
                    return;
                }
                ctx.request_repaint();
            }
            Err(err) => log::warn!("the new {} does not start: {err}", target.display()),
        }
    }
}

/// Runs `exe --version`. Without a display, a build that does not know the option cannot open a
/// window.
pub fn probe(exe: &Path) -> io::Result<()> {
    let mut command = probe_command(exe);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let deadline = Instant::now() + PROBE_TIMEOUT;
    let mut child = loop {
        match command.spawn() {
            // A process that another thread is starting has every open file until it runs its program,
            // so also the one that was just written.
            Err(err) if err.kind() == io::ErrorKind::ExecutableFileBusy && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            child => break child?,
        }
    };
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other(status.to_string()))
            };
        }
        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn probe_command(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    crate::host::clear_appimage_env(&mut command);
    crate::host::without_console(&mut command);
    command
        .arg("--version")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET");
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(inode: u64) -> Stamp {
        Stamp {
            inode,
            len: 1,
            modified: None,
        }
    }

    #[test]
    fn a_new_build_is_offered_once_it_stops_changing() {
        let mut watch = Watch::new(stamp(1));
        assert_eq!(watch.observe(Some(stamp(1))), None);
        // The linker removes the file and writes it again.
        assert_eq!(watch.observe(None), None);
        assert_eq!(watch.observe(None), None);
        assert_eq!(watch.observe(Some(Stamp { len: 0, ..stamp(2) })), None);
        assert_eq!(watch.observe(Some(stamp(2))), None);
        assert_eq!(watch.observe(Some(stamp(2))), Some(stamp(2)));
        assert_eq!(watch.observe(Some(stamp(2))), None);
        // A later build is offered again, the running one is not.
        assert_eq!(watch.observe(Some(stamp(3))), None);
        assert_eq!(watch.observe(Some(stamp(3))), Some(stamp(3)));
        assert_eq!(watch.observe(Some(stamp(1))), None);
        assert_eq!(watch.observe(Some(stamp(1))), None);
    }

    #[test]
    fn the_running_build_is_not_a_new_one() {
        let exe = std::env::current_exe().expect("the tests");
        assert_eq!(Stamp::of(&running_file()), Stamp::of(&exe));
    }

    #[cfg(windows)]
    #[test]
    fn a_takeover_waits_for_the_end_of_the_previous_process() {
        let mut command = Command::new("cmd.exe");
        let mut previous = command.stdin(Stdio::piped()).stdout(Stdio::null()).spawn().expect("cmd.exe starts");
        assert!(!wait_for_end(previous.id(), Duration::from_millis(50)));
        drop(previous.stdin.take()); // ends it
        assert!(wait_for_end(previous.id(), PROBE_TIMEOUT));
        previous.wait().expect("it ended");
        assert!(wait_for_end(previous.id(), Duration::ZERO));
    }

    #[cfg(unix)]
    #[test]
    fn a_build_that_does_not_start_is_refused() {
        assert!(probe(Path::new("/bin/true")).is_ok());
        assert!(probe(Path::new("/bin/false")).is_err());
        assert!(probe(Path::new("/nonexistent/tpui")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_new_build_that_is_still_open_elsewhere_is_waited_for() {
        use std::os::unix::fs::PermissionsExt as _;
        let path = std::env::temp_dir().join(format!("tpui-busy-{}", std::process::id()));
        std::fs::write(&path, "#!/bin/sh\n").expect("the program");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).expect("its mode");
        let open = std::fs::File::options().append(true).open(&path).expect("the program");
        let closes = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(open);
        });
        let started = probe(&path);
        closes.join().expect("a thread");
        std::fs::remove_file(&path).expect("the program");
        started.expect("a start");
    }

    #[test]
    fn probe_and_restart_commands_clear_appimage_runtime_env() {
        use std::ffi::OsStr;
        let probe_cmd = probe_command(Path::new("/tmp/tpui.AppImage"));
        let probe_envs: std::collections::HashMap<_, _> = probe_cmd.get_envs().collect();
        for var in crate::host::APPIMAGE_ENV_VARS {
            assert_eq!(probe_envs.get(OsStr::new(var)), Some(&None), "probe must remove {var}");
        }
        assert_eq!(probe_envs.get(OsStr::new("DISPLAY")), Some(&None));
        assert_eq!(probe_envs.get(OsStr::new("WAYLAND_DISPLAY")), Some(&None));
        assert!(!probe_envs.contains_key(OsStr::new("APPIMAGE_EXTRACT_AND_RUN")));

        let restart_cmd = restart_command(
            Path::new("/tmp/tpui.AppImage"),
            "ws://127.0.0.1:6767/ws",
            None,
            "dark",
            "update",
        );
        let restart_envs: std::collections::HashMap<_, _> = restart_cmd.get_envs().collect();
        for var in crate::host::APPIMAGE_ENV_VARS {
            assert_eq!(restart_envs.get(OsStr::new(var)), Some(&None), "restart must remove {var}");
        }
        assert_eq!(
            restart_envs.get(OsStr::new("PASEO_DAEMON_URL")),
            Some(&Some(OsStr::new("ws://127.0.0.1:6767/ws")))
        );
        assert_eq!(restart_envs.get(OsStr::new(TAKEOVER_ENV)), Some(&Some(OsStr::new("update"))));
        assert_eq!(restart_envs.get(OsStr::new("PASEO_DAEMON_PASSWORD")), Some(&None));
    }

    #[cfg(unix)]
    #[test]
    fn tp_managed_watch_target_follows_current_symlink_and_windows_pointer() {
        let root = std::env::temp_dir().join(format!("tpui-watch-target-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let opt = root.join("opt/turbopaseo");
        let r1 = opt.join("paseo-1-porffor-linux-x64");
        let r2 = opt.join("paseo-2-porffor-linux-x64");
        std::fs::create_dir_all(&r1).unwrap();
        std::fs::create_dir_all(&r2).unwrap();
        let bin1 = r1.join("tpui");
        let bin2 = r2.join("tpui");
        std::fs::write(&bin1, "v1").unwrap();
        std::fs::write(&bin2, "v2").unwrap();
        let current = opt.join("current");
        std::os::unix::fs::symlink(&r1, &current).unwrap();

        let target = watch_target(&bin1);
        assert_eq!(target, current.join("tpui"));
        let stamp1 = Stamp::of(&resolve_tp_target(&target)).unwrap();

        // Flip `current` symlink like `tp update` does.
        std::fs::remove_file(&current).unwrap();
        std::os::unix::fs::symlink(&r2, &current).unwrap();
        let stamp2 = Stamp::of(&resolve_tp_target(&target)).unwrap();
        assert_ne!(stamp1, stamp2);

        // Windows-style `current` text file pointing to release directory name.
        std::fs::remove_file(&current).unwrap();
        std::fs::write(&current, "paseo-2-porffor-linux-x64\n").unwrap();
        assert_eq!(resolve_tp_target(&bin1), bin2);

        // Non-tp executable stays untouched.
        let standalone = root.join("tpui.AppImage");
        std::fs::write(&standalone, "img").unwrap();
        assert_eq!(watch_target(&standalone), standalone);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn migrated_mac_bundle_resolves_from_tpui_app_to_turbopaseo_app() {
        let root = std::env::temp_dir().join(format!("tpui-update-mac-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let old_exe = root.join("Applications/TPUI.app/Contents/MacOS/TPUI");
        let new_exe = root.join("Applications/TurboPaseo.app/Contents/MacOS/TPUI");
        std::fs::create_dir_all(old_exe.parent().unwrap()).unwrap();
        std::fs::write(&old_exe, "old").unwrap();

        // Before migration, stays on TPUI.app.
        assert_eq!(resolve_tp_target(&old_exe), old_exe);

        // After migration creates TurboPaseo.app and removes TPUI.app, resolves to TurboPaseo.app.
        std::fs::create_dir_all(new_exe.parent().unwrap()).unwrap();
        std::fs::write(&new_exe, "new").unwrap();
        std::fs::remove_dir_all(root.join("Applications/TPUI.app")).unwrap();
        assert_eq!(resolve_tp_target(&old_exe), new_exe);
        assert_eq!(resolve_tp_target(&new_exe), new_exe);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn renamed_standalone_desktop_exe_preserves_exact_filename_on_restart() {
        for name in ["tpui-windows-x64.exe", "TurboPaseo.exe", "TPUI.exe"] {
            let desktop_exe = PathBuf::from(format!("/Users/Alice/Desktop/{name}"));
            assert_eq!(watch_target(&desktop_exe), desktop_exe);
            assert_eq!(resolve_tp_target(&desktop_exe), desktop_exe);
            let cmd = restart_command(&desktop_exe, "ws://127.0.0.1:6767/ws", None, "dark", "update");
            assert_eq!(cmd.get_program(), desktop_exe.as_os_str());
        }
    }
}
