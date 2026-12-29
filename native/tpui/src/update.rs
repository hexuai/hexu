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
const PREVIOUS_ENV: &str = "TPUI_PREVIOUS";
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
    Some(at.strftime("%b %-d %Y, %H:%M").to_string())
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
            Some(file) => (file.clone(), Stamp::of(&file)?),
            None => (std::env::current_exe().ok()?, Stamp::of(&running_file())?),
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
        let mut command = Command::new(&self.exe);
        command
            .args(["--theme", theme])
            .env("PASEO_DAEMON_URL", url)
            .env(TAKEOVER_ENV, reason);
        match password {
            Some(password) => command.env("PASEO_DAEMON_PASSWORD", password),
            None => command.env_remove("PASEO_DAEMON_PASSWORD"),
        };
        #[cfg(unix)]
        return std::os::unix::process::CommandExt::exec(&mut command);
        #[cfg(windows)]
        match command.env(PREVIOUS_ENV, std::process::id().to_string()).spawn() {
            Ok(_) => std::process::exit(0),
            Err(err) => err,
        }
    }
}

fn watch(exe: &Path, running: Stamp, ready: &Sender<()>, ctx: &egui::Context) {
    crate::perf::make_thread_idle();
    let mut watch = Watch::new(running);
    loop {
        std::thread::sleep(POLL_INTERVAL);
        if watch.observe(Stamp::of(exe)).is_none() {
            continue;
        }
        match probe(exe) {
            Ok(()) => {
                if let Err(crossbeam_channel::TrySendError::Disconnected(())) = ready.try_send(()) {
                    return;
                }
                ctx.request_repaint();
            }
            Err(err) => log::warn!("the new {} does not start: {err}", exe.display()),
        }
    }
}

/// Runs `exe --version`. Without a display, a build that does not know the option cannot open a
/// window.
pub fn probe(exe: &Path) -> io::Result<()> {
    let mut command = Command::new(exe);
    command.arg("--version").env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY").env_remove("WAYLAND_SOCKET");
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
}
