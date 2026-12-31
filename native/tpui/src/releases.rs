//! Fetches new releases for a tpui that nothing else updates: an AppImage, a Flatpak, the app of
//! macOS, or the program file alone. `update.rs` notices the new build and restarts into it.

use crate::known_good::Versions;
use crate::session::{state_dir, write_private};
use crate::update::Found;
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt::Display;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The tag that this build was released with. Only the release workflow sets it, so that a build of
/// one's own is never replaced.
const TAG: Option<&str> = option_env!("TPUI_RELEASE");
/// Names a server that stands in for GitHub, for tests. Any build is older than its releases.
const STAND_IN: &str = "TPUI_GITHUB";
const REPO: &str = "maci0/turbopaseo";
const FIRST_CHECK: Duration = Duration::from_secs(10);
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// After a check that failed, for example without a network.
const RETRY: Duration = Duration::from_secs(30 * 60);
/// A server that says nothing for this long ends a download.
const STALL: Duration = Duration::from_secs(30);
/// How long `flatpak`, which may have to download a runtime, or a tool of macOS may take.
const TOOL_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const MAX_DOWNLOAD: u64 = 1 << 30;
const MAX_API_RESPONSE: u64 = 4 << 20;
/// Keeps two windows from updating at once.
const LOCK: &str = "update.lock";
/// The last release installed for each package.
const INSTALLED: &str = "updates.json";
#[cfg(any(target_os = "macos", test))]
const MAC_APP_NAME: &str = "TurboPaseo.app";
#[cfg(any(target_os = "macos", test))]
const LEGACY_MAC_APP_NAME: &str = "TPUI.app";
#[cfg(target_os = "macos")]
pub(crate) const MAC_APP_EXE_REL: &str = "Contents/MacOS/TPUI";

type Result<T> = std::result::Result<T, String>;

/// The embedded release tag if this binary was built from a tagged TurboPaseo release.
pub fn release_tag() -> Option<&'static str> {
    TAG.map(str::trim).filter(|tag| !tag.is_empty())
}

/// Extracts the display version string from a release tag (`tpui-v1.0.0` -> `1.0.0`,
/// `v0.23.0-tp-12` -> `0.23.0-tp-12`).
pub fn version_from_tag(tag: &str) -> Option<&str> {
    let trimmed = tag.trim();
    let stripped = trimmed
        .strip_prefix("tpui-v")
        .or_else(|| trimmed.strip_prefix('v'))
        .unwrap_or(trimmed);
    (!stripped.is_empty()).then_some(stripped)
}

/// The version to show. Independent TPUI releases use `tpui-vX.Y.Z` tags; legacy combined
/// releases use `vX.Y.Z-tp-N` tags.
pub fn version() -> &'static str {
    release_tag()
        .and_then(version_from_tag)
        .unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// Base URL for GitHub releases (`TPUI_GITHUB` override in tests).
pub fn github_base() -> String {
    std::env::var(STAND_IN).ok().unwrap_or_else(|| "https://github.com".into())
}

/// The `opt/turbopaseo` folder of `tp` that `path` sits in.
pub(crate) fn tp_folder(path: &Path) -> Option<&Path> {
    let suffix = Path::new("opt").join("turbopaseo");
    path.ancestors().find(|folder| folder.ends_with(&suffix))
}

pub(crate) fn is_in_tp_prefix(path: &Path) -> bool {
    tp_folder(path).is_some()
}

/// The `opt/turbopaseo` folder of `tp` if it has installed this app.
#[cfg(target_os = "macos")]
pub(crate) fn tp_folder_of_app(app: &Path) -> Option<PathBuf> {
    let opt = mac_tp_prefix()?.join("opt").join("turbopaseo");
    let record = std::fs::read(opt.join("tpui-macos.json")).ok()?;
    let record: serde_json::Value = serde_json::from_slice(&record).ok()?;
    let path = record.get("path").and_then(serde_json::Value::as_str).map(Path::new);
    (path == Some(app) || path == Some(&mac_app_target(app))).then_some(opt)
}

/// Whether this running `tpui` binary (or AppImage) was installed and is managed by `tp`.
pub fn is_managed_by_tp() -> bool {
    if let Some(appimage) = crate::host::appimage() {
        return is_in_tp_prefix(&appimage);
    }
    std::env::current_exe().ok().is_some_and(|path| is_in_tp_prefix(&path))
}

/// Short label describing how this build is packaged.
pub fn package_label() -> &'static str {
    if is_managed_by_tp() {
        return if crate::host::appimage().is_some() {
            "AppImage, managed by tp"
        } else {
            "managed by tp"
        };
    }
    #[cfg(target_os = "linux")]
    if crate::host::is_flatpak() {
        return "Flatpak";
    }
    if crate::host::appimage().is_some() {
        return "AppImage";
    }
    #[cfg(target_os = "macos")]
    if std::env::current_exe()
        .ok()
        .and_then(|exe| exe.ancestors().nth(3).map(Path::to_owned))
        .is_some_and(|bundle| bundle.extension().is_some_and(|ext| ext == "app"))
    {
        return "macOS app";
    }
    if TAG.is_some_and(|tag| !tag.is_empty()) || std::env::var_os(STAND_IN).is_some() {
        "standalone"
    } else {
        "local build"
    }
}

/// Adds what was tried to an error.
fn failed<E: Display>(what: impl Display) -> impl FnOnce(E) -> String {
    move |error| format!("{what}: {error}")
}

/// What of this tpui a release replaces.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Package {
    /// One executable file, and its name in a release.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    File { path: PathBuf, asset: &'static str },
    #[cfg(target_os = "linux")]
    Flatpak,
    #[cfg(target_os = "macos")]
    App(PathBuf),
}

impl Package {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    fn of_this_process() -> Option<Self> {
        Self::for_linux(
            crate::host::is_flatpak(),
            crate::host::appimage(),
            std::env::current_exe().ok(),
        )
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    fn for_linux(is_flatpak: bool, appimage: Option<PathBuf>, exe: Option<PathBuf>) -> Option<Self> {
        if is_flatpak {
            return Some(Self::Flatpak);
        }
        if let Some(path) = appimage {
            // A `tp`-managed AppImage inside `opt/turbopaseo` is updated by `tp update`.
            return (!is_in_tp_prefix(&path)).then_some(Self::File {
                path,
                asset: "tpui-linux-x64.AppImage",
            });
        }
        let path = exe?;
        // `tp update` replaces what `tp` installed.
        (!is_in_tp_prefix(&path)).then_some(Self::File { path, asset: "tpui-linux-x64" })
    }

    #[cfg(target_os = "macos")]
    fn of_this_process() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let bundle = exe.ancestors().nth(3)?;
        bundle.extension().is_some_and(|name| name == "app").then(|| Self::App(bundle.to_owned()))
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    fn of_this_process() -> Option<Self> {
        Self::for_windows(std::env::current_exe().ok())
    }

    #[cfg(any(all(windows, target_arch = "x86_64"), test))]
    fn for_windows(exe: Option<PathBuf>) -> Option<Self> {
        let path = exe?;
        (!is_in_tp_prefix(&path)).then_some(Self::File { path, asset: "tpui-windows-x64.exe" })
    }

    #[cfg(not(any(all(any(target_os = "linux", windows), target_arch = "x86_64"), target_os = "macos")))]
    const fn of_this_process() -> Option<Self> {
        None
    }

    /// Release asset filename downloaded for this package.
    fn asset_name(&self) -> &'static str {
        match self {
            Self::File { asset, .. } => asset,
            #[cfg(target_os = "linux")]
            Self::Flatpak => "tpui-linux-x64.flatpak",
            #[cfg(target_os = "macos")]
            Self::App(_) => "tpui-macos.dmg",
        }
    }

    /// Tells packages apart in [`INSTALLED`].
    fn key(&self) -> String {
        match self {
            Self::File { path, .. } => path.to_string_lossy().into_owned(),
            #[cfg(target_os = "linux")]
            Self::Flatpak => "flatpak".into(),
            #[cfg(target_os = "macos")]
            Self::App(bundle) => mac_app_target(bundle).to_string_lossy().into_owned(),
        }
    }

    /// Downloads this package of the release `tag` and puts it in place of the present one.
    /// `keep` runs after the download has proven to start, right before the present one goes.
    fn install(&self, base: &str, tag: &str, keep: impl FnOnce() -> Result<()>) -> Result<()> {
        match self {
            Self::File { path, asset } => {
                let new = beside(path)?;
                let done = download(base, tag, asset, &new).and_then(|_| replace(path, &new, keep));
                let _ = std::fs::remove_file(&new);
                done
            }
            #[cfg(target_os = "linux")]
            Self::Flatpak => {
                if !crate::host::is_flatpak_of_user() {
                    return Err("this Flatpak is installed for all users".into());
                }
                let folder = std::env::var_os("XDG_CACHE_HOME").ok_or("the Flatpak has no cache folder")?;
                let file = Path::new(&folder).join("tpui-linux-x64.flatpak");
                let done = download(base, tag, "tpui-linux-x64.flatpak", &file).and_then(|_| {
                    let mut flatpak = crate::host::command("flatpak", &[]);
                    flatpak.args(["install", "--user", "--noninteractive", "-y", "--or-update"]);
                    run(flatpak.arg(&file))
                });
                let _ = std::fs::remove_file(&file);
                done
            }
            #[cfg(target_os = "macos")]
            Self::App(bundle) => {
                let target = mac_app_target(bundle);
                // On the same disk as the app, for the swap or rename. Made first, as it shows
                // whether this user may replace the app at all.
                let stage = beside(&target)?;
                let stage = stage.with_extension(crate::client::next_req_id("update"));
                std::fs::create_dir(&stage).map_err(failed(stage.display()))?;
                let done = install_app(base, tag, bundle, &target, &stage, keep);
                if done.is_ok() {
                    let _ = std::fs::remove_dir_all(&stage);
                }
                done
            }
        }
    }
}

/// Where the replacement of `path` is made ready.
pub(crate) fn beside(path: &Path) -> Result<PathBuf> {
    let name = path.file_name().ok_or("this program has no file name")?;
    Ok(path.with_file_name(format!(".{}.update", name.to_string_lossy())))
}

/// Puts the program `new` in place of `old`, if it starts. A process that runs from `old` keeps it.
fn replace(old: &Path, new: &Path, keep: impl FnOnce() -> Result<()>) -> Result<()> {
    #[cfg(windows)]
    recover_executable(old).map_err(failed(old.display()))?;
    let mode = std::fs::metadata(old).map_err(failed(old.display()))?.permissions();
    std::fs::set_permissions(new, mode).map_err(failed(new.display()))?;
    crate::update::probe(new).map_err(failed("the download does not start"))?;
    keep()?;
    swap(old, new).map_err(failed(old.display()))
}

/// Puts `new`, a program or an app of macOS, in place of `old`.
pub(crate) fn swap_in(old: &Path, new: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    if new.is_dir() {
        sync_tree(new)?;
        swap_bundles(new, old)?;
        return sync_bundle_parents(new, old);
    }
    swap(old, new)
}

#[cfg(not(windows))]
fn swap(old: &Path, new: &Path) -> std::io::Result<()> {
    std::fs::rename(new, old)
}

/// Windows file attribute helpers using `kernel32` directly so `Cargo.lock` stays unchanged.
#[cfg(windows)]
pub(crate) mod win_attrs {
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::Path;

    pub const FILE_ATTRIBUTE_HIDDEN: u32 = 0x0000_0002;
    pub const FILE_ATTRIBUTE_NORMAL: u32 = 0x0000_0080;
    pub const FILE_ATTRIBUTE_TEMPORARY: u32 = 0x0000_0100;
    #[cfg(test)]
    pub const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetFileAttributesW(file_name: *const u16, file_attributes: u32) -> i32;
        #[cfg(test)]
        fn GetFileAttributesW(file_name: *const u16) -> u32;
    }

    fn wide_null(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
    }

    /// Marks staging and set-aside files as hidden and temporary so Explorer never shows stray
    /// icons on the Desktop during self-update.
    pub fn hide_temp(path: &Path) {
        let wide = wide_null(path);
        // SAFETY: `wide` is a null-terminated UTF-16 path string.
        let _ = unsafe { SetFileAttributesW(wide.as_ptr(), FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_TEMPORARY) };
    }

    /// Restores normal file attributes after moving a staged update into the executable's place.
    pub fn show_normal(path: &Path) {
        let wide = wide_null(path);
        // SAFETY: `wide` is a null-terminated UTF-16 path string.
        let _ = unsafe { SetFileAttributesW(wide.as_ptr(), FILE_ATTRIBUTE_NORMAL) };
    }

    #[cfg(test)]
    pub fn get(path: &Path) -> Option<u32> {
        let wide = wide_null(path);
        // SAFETY: `wide` is a null-terminated UTF-16 path string.
        let attrs = unsafe { GetFileAttributesW(wide.as_ptr()) };
        (attrs != INVALID_FILE_ATTRIBUTES).then_some(attrs)
    }
}

/// Windows renames the file of a running program, but does not replace or delete it.
#[cfg(windows)]
fn swap(old: &Path, new: &Path) -> std::io::Result<()> {
    recover_executable(old)?;
    let ready = new.with_extension("ready.exe");
    rename_scanned(new, &ready)?;
    let result = swap_ready(old, &ready);
    let _ = std::fs::remove_file(&ready);
    result
}

#[cfg(windows)]
fn swap_ready(old: &Path, ready: &Path) -> std::io::Result<()> {
    if !old.try_exists()? {
        rename_scanned(ready, old)?;
        win_attrs::show_normal(old);
        return Ok(());
    }
    let free = set_aside(old).find(|file| !file.exists() || std::fs::remove_file(file).is_ok());
    let aside = free.ok_or_else(|| std::io::Error::other("too many old versions still run"))?;
    win_attrs::hide_temp(ready);
    win_attrs::hide_temp(old);
    if let Err(error) = rename_scanned(old, &aside) {
        win_attrs::show_normal(old);
        return Err(error);
    }
    win_attrs::hide_temp(&aside);
    match rename_scanned(ready, old) {
        Ok(()) => {
            win_attrs::show_normal(old);
            Ok(())
        }
        Err(error) => {
            if let Err(restore_error) = rename_scanned(&aside, old) {
                log::error!("{} is now {}: {restore_error}", old.display(), aside.display());
            } else {
                win_attrs::show_normal(old);
            }
            Err(error)
        }
    }
}

#[cfg(windows)]
fn recover_executable(program: &Path) -> std::io::Result<()> {
    if !program.try_exists()?
        && let Some(backup) = set_aside(program).find(|path| path.is_file())
    {
        rename_scanned(&backup, program)?;
        win_attrs::show_normal(program);
    }
    Ok(())
}

#[cfg(windows)]
fn recover_and_cleanup_windows(program: &Path, state: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(state)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(state.join(LOCK))?;
    if lock.try_lock().is_ok() {
        recover_executable(program)?;
        if program.is_file() {
            cleanup_old(program);
        }
    }
    Ok(())
}

/// The names that replaced builds of `program` get. Each window that still runs one keeps its name.
#[cfg(any(windows, test))]
fn set_aside(program: &Path) -> impl Iterator<Item = PathBuf> {
    let name = program.file_name().unwrap_or_default().to_string_lossy().into_owned();
    (0..10).map(move |count| program.with_file_name(format!(".{name}.{count}.old")))
}

/// Removes old executables set aside beside `program`, retrying briefly when an antivirus scanner
/// or an exiting previous instance still holds a handle open.
#[cfg(any(windows, test))]
fn cleanup_old_with(
    program: &Path,
    max_wait: Duration,
    step: Duration,
    mut remove: impl FnMut(&Path) -> std::io::Result<()>,
) {
    let mut remaining: Vec<PathBuf> = set_aside(program).filter(|file| file.exists()).collect();
    if remaining.is_empty() {
        return;
    }
    let deadline = Instant::now() + max_wait;
    loop {
        remaining.retain(|file| match remove(file) {
            Ok(()) => false,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => file.exists(),
        });
        if remaining.is_empty() || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(step);
    }
}

#[cfg(windows)]
fn cleanup_old(program: &Path) {
    cleanup_old_with(program, Duration::from_secs(5), Duration::from_millis(200), |path: &Path| {
        std::fs::remove_file(path)
    });
}

/// Renames a file that a virus scanner may have open for a moment, since it is new or just ran.
#[cfg(windows)]
pub(crate) fn rename_scanned(from: &Path, to: &Path) -> std::io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match std::fs::rename(from, to) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(100));
            }
            done => return done,
        }
    }
}

/// Target `.app` path for a macOS self-update. Legacy `TPUI.app` installs migrate in place to
/// `TurboPaseo.app` in the same folder; other bundle names stay unchanged.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn mac_app_target(bundle: &Path) -> PathBuf {
    if bundle.file_name() == Some(std::ffi::OsStr::new(LEGACY_MAC_APP_NAME)) {
        bundle.with_file_name(MAC_APP_NAME)
    } else {
        bundle.to_owned()
    }
}

/// Finds `TurboPaseo.app` (or legacy `TPUI.app` from older releases) inside a mounted DMG.
#[cfg(any(target_os = "macos", test))]
fn find_dmg_app(disk: &Path) -> Result<PathBuf> {
    for name in [MAC_APP_NAME, LEGACY_MAC_APP_NAME] {
        let candidate = disk.join(name);
        if candidate.is_dir() {
            return Ok(candidate);
        }
    }
    Err(format!(
        "{}: neither {MAC_APP_NAME} nor {LEGACY_MAC_APP_NAME} found in disk image",
        disk.display()
    ))
}

/// Moves or swaps `staged` into `target`, then removes any legacy `TPUI.app` after `target` is
/// safely in place.
#[cfg(any(target_os = "macos", test))]
fn install_staged_mac_bundle(
    staged: &Path,
    running_bundle: &Path,
    target: &Path,
    swap_existing: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> Result<()> {
    #[cfg(target_os = "macos")]
    sync_tree(staged).map_err(failed(staged.display()))?;
    if target.exists() {
        swap_existing(staged, target).map_err(failed(target.display()))?;
    } else {
        std::fs::rename(staged, target).map_err(failed(target.display()))?;
    }
    #[cfg(target_os = "macos")]
    {
        if let Err(err) = sync_bundle_parents(staged, target) {
            log::warn!(
                "could not sync installed bundle {}: {err}",
                target.display()
            );
            return Err(format!("Could not sync {}", target.display()));
        }
    }
    if running_bundle != target && running_bundle.exists() {
        if let Err(err) = std::fs::remove_dir_all(running_bundle) {
            log::warn!("could not remove old {}: {err}", running_bundle.display());
        }
    } else if target.file_name() == Some(std::ffi::OsStr::new(MAC_APP_NAME)) {
        let sibling = target.with_file_name(LEGACY_MAC_APP_NAME);
        if sibling.is_dir()
            && let Err(err) = std::fs::remove_dir_all(&sibling)
        {
            log::warn!("could not remove old {}: {err}", sibling.display());
        }
    }
    Ok(())
}

/// Updates `opt/turbopaseo/tpui-macos.json` if it already exists and tracks `running_bundle` or
/// `target`, keeping `tp update` in sync after a macOS self-update or `TPUI.app` migration.
#[cfg(any(target_os = "macos", test))]
fn sync_mac_record(prefix: &Path, running_bundle: &Path, target: &Path, tag: &str, sha256: &str) {
    let opt = prefix.join("opt").join("turbopaseo");
    let record_path = opt.join("tpui-macos.json");
    let Ok(bytes) = std::fs::read(&record_path) else { return };
    let Ok(mut value) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return };
    let Some(obj) = value.as_object_mut() else { return };
    let tracked = obj.get("path").and_then(serde_json::Value::as_str).map(Path::new);
    if tracked != Some(running_bundle) && tracked != Some(target) {
        return;
    }
    obj.insert("tag".into(), serde_json::Value::String(tag.to_owned()));
    obj.insert("sha256".into(), serde_json::Value::String(sha256.to_owned()));
    obj.insert("path".into(), serde_json::Value::String(target.to_string_lossy().into_owned()));
    let Ok(mut out) = serde_json::to_vec(&value) else { return };
    out.push(b'\n');
    if let Err(err) = write_private(&opt, "tpui-macos.json", &out) {
        log::warn!("could not update {}: {err}", record_path.display());
    }
}

#[cfg(target_os = "macos")]
fn mac_tp_prefix() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    std::env::var_os("TP_PREFIX")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".local")))
}

#[cfg(target_os = "macos")]
pub(crate) fn swap_bundles(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt as _;
    let cpath = |path: &Path| {
        std::ffi::CString::new(path.as_os_str().as_bytes())
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidInput, err))
    };
    let (from, to) = (cpath(from)?, cpath(to)?);
    // SAFETY: both are paths that end with a zero byte.
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(unix)]
pub(crate) fn sync_tree(dir: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            sync_tree(&entry.path())?;
        } else if kind.is_file() {
            std::fs::File::open(entry.path())?.sync_all()?;
        }
    }
    std::fs::File::open(dir)?.sync_all()
}

#[cfg(target_os = "macos")]
pub(crate) fn sync_bundle_parents(staged: &Path, target: &Path) -> std::io::Result<()> {
    std::fs::File::open(target.parent().unwrap())?.sync_all()?;
    std::fs::File::open(staged.parent().unwrap())?.sync_all()
}

/// Takes the app out of the disk image of the release `tag` and installs it at `target`,
/// migrating legacy `TPUI.app` bundles to `TurboPaseo.app`.
#[cfg(target_os = "macos")]
fn install_app(
    base: &str,
    tag: &str,
    bundle: &Path,
    target: &Path,
    stage: &Path,
    keep: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let work = std::env::temp_dir().join("tpui-update");
    let (image, disk, app) = (work.join("tpui.dmg"), work.join("disk"), stage.join(MAC_APP_NAME));
    let eject = || run(Command::new("hdiutil").args(["detach", "-quiet", "-force"]).arg(&disk));
    if disk.exists() {
        let _ = eject(); // left by a tpui that was ended meanwhile
    }
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&disk).map_err(failed(disk.display()))?;
    let done = download(base, tag, "tpui-macos.dmg", &image).and_then(|sha256| {
        let mut attach = Command::new("hdiutil");
        attach.args(["attach", "-quiet", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"]);
        run(attach.arg(&disk).arg(&image))?;
        let copied = find_dmg_app(&disk).and_then(|source| run(Command::new("ditto").arg(source).arg(&app)));
        copied.and(eject()).map(|()| sha256)
    });
    let _ = std::fs::remove_dir_all(&work);
    let sha256 = done?;
    crate::update::probe(&app.join(MAC_APP_EXE_REL)).map_err(failed("the download does not start"))?;
    keep()?;
    install_staged_mac_bundle(&app, bundle, target, swap_bundles)?;
    if let Some(prefix) = mac_tp_prefix() {
        sync_mac_record(&prefix, bundle, target, tag, &sha256);
    }
    Ok(())
}

/// Runs a tool to its end. Its last line of errors tells why it failed.
pub(crate) fn run(command: &mut Command) -> Result<()> {
    let name = command.get_program().to_string_lossy().into_owned();
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(failed(&name))?;
    let deadline = Instant::now() + TOOL_TIMEOUT;
    let status = loop {
        match child.try_wait().map_err(failed(&name))? {
            Some(status) => break status,
            None if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{name} took too long"));
            }
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    if status.success() {
        return Ok(());
    }
    let mut text = String::new();
    let _ = child.stderr.take().map(|err| err.take(1 << 16).read_to_string(&mut text));
    let line = text.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or_default();
    Err(format!("{name}: {status} {}", line.chars().take(200).collect::<String>()))
}

fn agent(base: &str, redirects: u32) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .https_only(base.starts_with("https://"))
        .max_redirects(redirects)
        .user_agent("tpui")
        .timeout_connect(Some(STALL))
        .timeout_recv_response(Some(STALL))
        .timeout_per_read(Some(STALL))
        .build();
    ureq::Agent::new_with_config(config)
}

fn api_base(base: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    if trimmed == "https://github.com" {
        "https://api.github.com".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn is_valid_tag(tag: &str) -> bool {
    !tag.is_empty() && tag.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

#[derive(Clone, Debug, serde::Deserialize)]
struct ApiRelease {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Clone, Debug, serde::Deserialize)]
struct ApiAsset {
    #[serde(default)]
    name: String,
}

/// Picks the newest non-draft, non-prerelease release containing `asset`, supporting both
/// `tpui-v*` and legacy `v*-tp-*` tags.
fn select_latest_ui_tag(releases: &[ApiRelease], asset: &str) -> Option<String> {
    let mut best: Option<&str> = None;
    for release in releases {
        if release.draft || release.prerelease || !is_valid_tag(&release.tag_name) {
            continue;
        }
        if !release.assets.iter().any(|entry| entry.name == asset) {
            continue;
        }
        if best.is_none_or(|current| is_newer(&release.tag_name, current)) {
            best = Some(&release.tag_name);
        }
    }
    best.map(str::to_owned)
}

fn fetch_releases_list(base: &str, count: usize) -> Result<Vec<ApiRelease>> {
    let url = format!("{}/repos/{REPO}/releases?per_page={count}", api_base(base));
    let response = agent(base, 5)
        .get(&url)
        .header("accept", "application/vnd.github+json")
        .call()
        .map_err(failed(&url))?;
    let mut text = String::new();
    response
        .into_body()
        .into_with_config()
        .limit(MAX_API_RESPONSE)
        .reader()
        .read_to_string(&mut text)
        .map_err(failed(&url))?;
    serde_json::from_str(&text).map_err(failed(&url))
}

/// The tag of the newest release. Its page redirects there, without the request limit of the API.
pub fn latest_tag(base: &str) -> Result<String> {
    let url = format!("{base}/{REPO}/releases/latest");
    let response = agent(base, 0).get(&url).call().map_err(failed(&url))?;
    let target = response.headers().get("location").and_then(|value| value.to_str().ok());
    let tag = target.and_then(|url| url.rsplit_once("/releases/tag/")).map_or("", |(_, tag)| tag);
    is_valid_tag(tag).then(|| tag.to_owned()).ok_or_else(|| format!("{url}: no release"))
}

/// Resolves the newest non-draft, non-prerelease release containing `asset` (supporting both
/// `tpui-v*` and `v*-tp-*` tags), falling back to `/releases/latest` if the API is unavailable.
pub fn latest_tag_for_asset(base: &str, asset: &str) -> Result<String> {
    match fetch_releases_list(base, 20) {
        Ok(releases) => {
            if let Some(tag) = select_latest_ui_tag(&releases, asset) {
                return Ok(tag);
            }
            latest_tag(base)
        }
        Err(api_err) => {
            log::debug!("releases API lookup failed ({api_err}); falling back to /releases/latest");
            latest_tag(base)
        }
    }
}

/// Prefer the independent CLI track. macOS builds can still be on a combined release.
pub(crate) fn latest_cli(base: &str, assets: &[&'static str]) -> Result<(String, &'static str)> {
    let mut best: Option<(String, &'static str)> = None;
    for release in fetch_releases_list(base, 100)? {
        let tag = release.tag_name;
        if release.draft || release.prerelease || !is_valid_tag(&tag) {
            continue;
        }
        let Some(&asset) = assets.iter().find(|&&name| release.assets.iter().any(|a| a.name == name)) else {
            continue;
        };
        let dedicated = tag.starts_with("tp-v");
        if !dedicated && !(asset.starts_with("tp-darwin-") && tag.starts_with('v') && tag.contains("-tp-")) {
            continue;
        }
        if best.as_ref().is_none_or(|(old, _)| {
            let previous = old.starts_with("tp-v");
            if dedicated == previous { is_newer(&tag, old) } else { dedicated }
        }) {
            best = Some((tag, asset));
        }
    }
    best.ok_or_else(|| "No compatible tp release found.".to_owned())
}

fn version_numbers(tag: &str) -> Vec<u64> {
    tag.split(|c: char| !c.is_ascii_digit())
        .filter_map(|number| number.parse().ok())
        .collect()
}

fn is_combined_tp_tag(tag: &str) -> bool {
    tag.starts_with('v') && tag.contains("-tp-")
}

/// Compares two release tags for TPUI updates. Dedicated `tpui-v*` tags (independent TPUI semver)
/// sort ahead of legacy `v*-tp-*` tags so `v0.23.0-tp-12 -> tpui-v1.0.0 -> tpui-v1.0.1` is
/// strictly monotonic and never collides with daemon release tags.
pub fn is_newer(tag: &str, than: &str) -> bool {
    let key = |tag: &str| -> (u8, Vec<u64>) {
        (u8::from(tag.starts_with("tpui-v")), version_numbers(tag))
    };
    key(tag) > key(than)
}

/// Whether published release `tag` is strictly newer than a running build identified by
/// `own_tag` and `own_pkg_version` (`CARGO_PKG_VERSION`). When a combined `v*-tp-*` build checks
/// a dedicated `tpui-v*` tag, compare version numbers against `own_pkg_version` so a combined
/// build never replaces itself with the same or an older `tpui-v*` release.
pub fn is_update_available(tag: &str, own_tag: &str, own_pkg_version: &str) -> bool {
    if is_combined_tp_tag(own_tag) && tag.starts_with("tpui-v") {
        let own_numbers = version_numbers(own_pkg_version);
        if own_numbers.is_empty() {
            return false;
        }
        return version_numbers(tag) > own_numbers;
    }
    is_newer(tag, own_tag)
}

/// Whether a running build identified by `own_tag` and `own_pkg_version` (`CARGO_PKG_VERSION`)
/// is strictly newer than `other_tag`.
pub fn is_build_newer(own_tag: &str, own_pkg_version: &str, other_tag: &str) -> bool {
    if is_combined_tp_tag(own_tag) && other_tag.starts_with("tpui-v") {
        let own_numbers = version_numbers(own_pkg_version);
        if own_numbers.is_empty() {
            return false;
        }
        return own_numbers > version_numbers(other_tag);
    }
    is_newer(own_tag, other_tag)
}

/// Writes a file of the release `tag` to the new file `to`, compares it with its published sum,
/// and returns the verified SHA-256 hex digest.
pub(crate) fn download(base: &str, tag: &str, asset: &str, to: &Path) -> Result<String> {
    let _ = std::fs::remove_file(to);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::attributes(
        &mut options,
        win_attrs::FILE_ATTRIBUTE_HIDDEN | win_attrs::FILE_ATTRIBUTE_TEMPORARY,
    );
    let mut out = options.open(to).map_err(failed(to.display()))?;
    let agent = agent(base, 10);
    let url = format!("{base}/{REPO}/releases/download/{tag}/{asset}");
    let get = |url: &str, limit| {
        let response = agent.get(url).call().map_err(failed(url))?;
        Ok::<_, String>(response.into_body().into_with_config().limit(limit).reader())
    };
    let mut sum = String::new();
    match get(&format!("{url}.sha256"), 1024) {
        Ok(mut reader) => {
            reader.read_to_string(&mut sum).map_err(failed(&url))?;
        }
        Err(error) if tag.starts_with("tp-v") => {
            let sums = format!("{base}/{REPO}/releases/download/{tag}/SHA256SUMS");
            get(&sums, 1 << 16)?.read_to_string(&mut sum).map_err(failed(&sums))?;
            sum = sum.lines().find(|line| {
                line.split_whitespace().nth(1).is_some_and(|name| name.trim_start_matches('*') == asset)
            }).ok_or(error)?.to_owned();
        }
        Err(error) => return Err(error),
    }
    let mut body = get(&url, MAX_DOWNLOAD)?;
    let (mut hash, mut buffer) = (Sha256::new(), vec![0; 1 << 16]);
    loop {
        let read = body.read(&mut buffer).map_err(failed(&url))?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
        out.write_all(&buffer[..read]).map_err(failed(to.display()))?;
    }
    let found: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    if sum.split_whitespace().next() != Some(found.as_str()) {
        return Err(format!("{asset} does not match its SHA-256 sum"));
    }
    out.sync_all().map_err(failed(to.display()))?;
    Ok(found)
}

/// The first 12 digits of the SHA-256 sum of `bytes`.
pub(crate) fn short_sum(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().take(6).map(|byte| format!("{byte:02x}")).collect()
}

/// Notes that `version` took the place of the release that was installed last for `program`.
pub(crate) fn note_return(program: &Path, version: &str) {
    #[cfg(target_os = "macos")]
    if let Some(prefix) = mac_tp_prefix() {
        // The sum is that of a disk image, which this app no longer has.
        sync_mac_record(&prefix, program, program, version, "");
    }
    #[cfg(not(target_os = "macos"))]
    let _ = version;
    let Some(state) = state_dir().filter(|_| !cfg!(test)) else { return };
    let Ok(text) = std::fs::read(state.join(INSTALLED)) else { return };
    let mut installed: BTreeMap<String, String> = serde_json::from_slice(&text).unwrap_or_default();
    if installed.remove(program.to_string_lossy().as_ref()).is_some()
        && let Ok(text) = serde_json::to_vec(&installed)
        && let Err(error) = write_private(&state, INSTALLED, &text)
    {
        log::warn!("{INSTALLED}: {error}");
    }
}

/// Outcome of checking for a newer release of this tpui package.
#[derive(Clone, Debug, PartialEq, Eq)]
enum CheckOutcome {
    UpToDate { tag: String },
    Available { tag: String },
    Installed { tag: String },
    Busy,
}

/// Current state of standalone TPUI release checks, shown in Settings → Updates.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum ReleaseStatus {
    #[default]
    Idle,
    Checking,
    Downloading(String),
    UpToDate { latest: String },
    Available { latest: String },
    Installed { latest: String },
    Failed(String),
}

impl ReleaseStatus {
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Downloading(_))
    }
}

/// Checks for a new release and, when `install` is true, downloads and installs it. One that did not
/// start here stays available.
#[allow(clippy::too_many_arguments)]
fn check_with(
    package: &Package,
    base: &str,
    own: &str,
    own_pkg_version: &str,
    state: &Path,
    versions: Option<&Versions>,
    install: bool,
    tell: impl Fn(ReleaseStatus),
) -> Result<CheckOutcome> {
    let tag = latest_tag_for_asset(base, package.asset_name())?;
    if !is_update_available(&tag, own, own_pkg_version) {
        return Ok(CheckOutcome::UpToDate { tag });
    }
    let text = std::fs::read(state.join(INSTALLED)).unwrap_or_default();
    let mut installed: BTreeMap<String, String> = serde_json::from_slice(&text).unwrap_or_default();
    // A build that calls itself older than its release would otherwise be installed at each start.
    if installed.get(&package.key()) == Some(&tag) {
        return Ok(CheckOutcome::UpToDate { tag });
    }
    let is_skipped = versions.and_then(Versions::skipped).is_some_and(|skipped| skipped.tag == tag);
    if !install || is_skipped {
        return Ok(CheckOutcome::Available { tag });
    }
    std::fs::create_dir_all(state).map_err(failed(state.display()))?;
    let mut lock_opts = File::options();
    lock_opts.create(true).truncate(false).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut lock_opts, 0o600);
    let lock = lock_opts.open(state.join(LOCK));
    let lock = lock.map_err(failed(LOCK))?;
    if lock.try_lock().is_err() {
        return Ok(CheckOutcome::Busy); // another window is at it, and this one will see the new build
    }
    // Re-read after acquiring the lock in case another window just finished installing `tag`.
    let text = std::fs::read(state.join(INSTALLED)).unwrap_or_default();
    installed = serde_json::from_slice(&text).unwrap_or_default();
    if installed.get(&package.key()) == Some(&tag) {
        return Ok(CheckOutcome::UpToDate { tag });
    }
    tell(ReleaseStatus::Downloading(tag.clone()));
    let is_expected = std::cell::Cell::new(false);
    let keep = || {
        let Some(versions) = versions else { return Ok(()) };
        is_expected.set(true);
        let present = if own.is_empty() { release_tag().unwrap_or("") } else { own };
        versions.expect(&tag, present).map_err(failed("the present version could not be kept"))
    };
    let done = package.install(base, &tag, keep);
    if let Err(error) = done {
        if let Some(versions) = versions.filter(|_| is_expected.get()) {
            versions.forget();
        }
        let message = format!("{tag} is available, but was not installed: {error}");
        tell(ReleaseStatus::Failed(message.clone()));
        return Err(message);
    }
    log::info!("installed {tag}");
    installed.insert(package.key(), tag.clone());
    let text = serde_json::to_vec(&installed).map_err(failed(INSTALLED))?;
    write_private(state, INSTALLED, &text).map_err(failed(INSTALLED))?;
    Ok(CheckOutcome::Installed { tag })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wake {
    Auto,
    ManualCheck,
    ManualInstall,
}

/// Looks for new releases in the background, also when they are not to be installed.
pub struct Releases {
    is_on: Arc<AtomicBool>,
    wake: Sender<Wake>,
    updates: Receiver<ReleaseStatus>,
    /// Detailed status of release checks and downloads.
    pub status: ReleaseStatus,
}

fn watch_own_tag(tag: Option<&'static str>, stand_in: Option<&str>, scripted: bool) -> Option<&'static str> {
    if scripted {
        return None;
    }
    tag.filter(|tag| !tag.is_empty() && stand_in.is_none())
        .or_else(|| stand_in.is_some().then_some("v0"))
}

impl Releases {
    /// Returns `None` for a build that does not update itself. `found` is told of each installed
    /// release.
    pub fn watch(is_on: bool, found: Sender<Found>, ctx: &egui::Context) -> Option<Self> {
        let stand_in = std::env::var(STAND_IN).ok();
        let scripted = cfg!(feature = "bench") && std::env::var_os("TPUI_SCRIPT").is_some();
        let own = watch_own_tag(TAG, stand_in.as_deref(), scripted)?;
        let base = stand_in.unwrap_or_else(|| "https://github.com".into());
        let (package, state) = (Package::of_this_process()?, state_dir()?);
        let is_on = Arc::new(AtomicBool::new(is_on));
        let (wake, woken) = crossbeam_channel::bounded(4);
        let (tx, updates) = crossbeam_channel::unbounded();
        let (on, ctx) = (is_on.clone(), ctx.clone());
        let work = move || {
            crate::perf::make_thread_idle();
            #[cfg(windows)]
            if let Package::File { path, .. } = &package {
                // Clean up previous `.old` files right after startup (retrying briefly for AV locks).
                if let Err(err) = recover_and_cleanup_windows(path, &state) {
                    log::warn!("Could not recover or clean up {}: {err}", path.display());
                }
            }
            let mut wait = FIRST_CHECK;
            loop {
                let trigger = match woken.recv_timeout(wait) {
                    Ok(trigger) => trigger,
                    Err(RecvTimeoutError::Timeout) => Wake::Auto,
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                #[cfg(windows)]
                if let Package::File { path, .. } = &package {
                    // Those that still run stay.
                    if let Err(err) = recover_and_cleanup_windows(path, &state) {
                        log::warn!("Could not recover or clean up {}: {err}", path.display());
                    }
                }
                wait = INTERVAL;
                let manual = trigger != Wake::Auto;
                let install = trigger == Wake::ManualInstall || on.load(Ordering::Relaxed);
                let versions = Versions::of_this_process();
                if trigger == Wake::ManualInstall
                    && let Some(versions) = &versions
                    && versions.skipped().is_some()
                {
                    versions.unskip();
                    let _ = found.send(Found::Skipped(None));
                }
                let tell = |status: ReleaseStatus| {
                    let _ = tx.send(status);
                    ctx.request_repaint();
                };
                if manual {
                    tell(ReleaseStatus::Checking);
                }
                match check_with(&package, &base, own, env!("CARGO_PKG_VERSION"), &state, versions.as_ref(), install, &tell) {
                    Ok(CheckOutcome::Installed { tag }) => {
                        let _ = found.send(Found::Ready(Some(tag.clone())));
                        tell(ReleaseStatus::Installed { latest: tag });
                        ctx.request_repaint();
                    }
                    Ok(CheckOutcome::Available { tag }) => {
                        tell(ReleaseStatus::Available { latest: tag });
                    }
                    Ok(CheckOutcome::UpToDate { tag }) => {
                        if manual {
                            tell(ReleaseStatus::UpToDate { latest: tag });
                        }
                    }
                    Ok(CheckOutcome::Busy) => {
                        if manual {
                            tell(ReleaseStatus::Idle);
                        }
                    }
                    Err(error) => {
                        log::warn!("no update: {error}");
                        if manual {
                            tell(ReleaseStatus::Failed(error));
                        }
                        wait = RETRY;
                    }
                }
            }
        };
        std::thread::Builder::new().name("tpui-releases".into()).spawn(work).ok()?;
        Some(Self {
            is_on,
            wake,
            updates,
            status: ReleaseStatus::Idle,
        })
    }

    /// Triggers an immediate check on the background worker without waiting 6 hours.
    pub fn check_now(&mut self) {
        if !self.status.is_busy() {
            self.status = ReleaseStatus::Checking;
            let _ = self.wake.try_send(Wake::ManualCheck);
        }
    }

    /// Downloads and installs the latest release immediately, even if automatic downloads are off.
    pub fn install_now(&mut self) {
        if !self.status.is_busy() {
            self.status = ReleaseStatus::Checking;
            let _ = self.wake.try_send(Wake::ManualInstall);
        }
    }

    /// Takes the setting, which looks for a release at once when it was turned on, and the latest status.
    pub fn poll(&mut self, is_on: bool) {
        if !self.is_on.swap(is_on, Ordering::Relaxed) && is_on {
            let _ = self.wake.try_send(Wake::Auto);
        }
        while let Ok(status) = self.updates.try_recv() {
            self.status = status;
        }
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn a_running_program_is_replaced_and_removed_later() {
        let folder = std::env::temp_dir().join(format!("tpui-releases-running-{}", std::process::id()));
        std::fs::create_dir(&folder).expect("a folder");
        let (program, new) = (folder.join("app.exe"), folder.join("new.exe"));
        let shell = std::env::var_os("ComSpec").expect("Windows names its shell");
        std::fs::copy(shell, &program).expect("a program");
        let start = || {
            let mut command = Command::new(&program);
            command.stdin(Stdio::piped()).stdout(Stdio::null()).spawn().expect("the program starts")
        };
        let olds = || set_aside(&program).filter(|file| file.exists()).count();
        // The second update finds the first old build still running.
        let mut running = Vec::new();
        for count in 1..=2 {
            running.push(start());
            assert!(std::fs::remove_file(&program).is_err(), "a running program cannot be deleted");
            std::fs::copy(&program, &new).expect("a new build");
            replace(&program, &new, || Ok(())).expect("replaced");
            assert!(program.exists() && !new.exists());
            assert_eq!(olds(), count);
            let prog_attrs = win_attrs::get(&program).expect("program attributes");
            assert_eq!(
                prog_attrs & (win_attrs::FILE_ATTRIBUTE_HIDDEN | win_attrs::FILE_ATTRIBUTE_TEMPORARY),
                0,
                "replaced executable must stay visible"
            );
            for aside in set_aside(&program).filter(|file| file.exists()) {
                let attrs = win_attrs::get(&aside).expect("aside attributes");
                assert_ne!(attrs & win_attrs::FILE_ATTRIBUTE_HIDDEN, 0, "aside must be hidden");
                assert_ne!(attrs & win_attrs::FILE_ATTRIBUTE_TEMPORARY, 0, "aside must be temporary");
            }
        }
        assert!(running.iter_mut().all(|child| child.try_wait().expect("a status").is_none()));
        // Without a new build the old one comes back.
        assert!(swap(&program, &new).is_err());
        assert!(program.exists());
        let restored_attrs = win_attrs::get(&program).expect("restored program attributes");
        assert_eq!(
            restored_attrs & (win_attrs::FILE_ATTRIBUTE_HIDDEN | win_attrs::FILE_ATTRIBUTE_TEMPORARY),
            0,
            "rolled-back executable must stay visible"
        );
        for mut child in running {
            drop(child.stdin.take());
            child.wait().expect("it ends");
        }
        std::fs::copy(&program, &new).expect("a new build");
        replace(&program, &new, || Ok(())).expect("replaced");
        assert_eq!(olds(), 2, "the names are used again");
        cleanup_old(&program);
        assert_eq!(olds(), 0, "cleanup removes old executables once exited");
        std::fs::remove_dir_all(&folder).expect("nothing is in use");
    }
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt as _;
    use std::sync::Mutex;

    /// Serves one release with `files` (via both the releases API and `/releases/latest`),
    /// and lists the requests.
    pub(crate) fn serve(tag: &str, files: Vec<(String, Vec<u8>)>) -> (String, Arc<Mutex<Vec<String>>>) {
        let assets: Vec<serde_json::Value> = if files.is_empty() {
            vec![serde_json::json!({ "name": "tpui" })]
        } else {
            files.iter().map(|(name, _)| serde_json::json!({ "name": name })).collect()
        };
        let api_body = serde_json::json!([{
            "tag_name": tag,
            "draft": false,
            "prerelease": false,
            "assets": assets,
        }])
        .to_string()
        .into_bytes();
        serve_custom(tag, Some(api_body), files.into_iter().map(|(n, b)| (tag.to_owned(), n, b)).collect())
    }

    /// Serves custom `/releases/latest`, optional `/repos/{REPO}/releases` JSON (or 403 when None),
    /// and downloadable `(tag, asset, bytes)` entries.
    pub(crate) fn serve_custom(
        latest_tag: &str,
        api_json: Option<Vec<u8>>,
        files: Vec<(String, String, Vec<u8>)>,
    ) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let base = format!("http://{}", listener.local_addr().expect("an address"));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (latest_tag, asked) = (latest_tag.to_owned(), seen.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.expect("a connection");
                let mut lines = BufReader::new(stream.try_clone().expect("a copy")).lines();
                let line = lines.next().expect("a request").expect("text");
                let path = line.split(' ').nth(1).expect("a path").to_owned();
                while lines.next().is_some_and(|line| line.is_ok_and(|line| !line.is_empty())) {}
                let found = files
                    .iter()
                    .find(|(tag, name, _)| path == format!("/{REPO}/releases/download/{tag}/{name}"));
                let (head, body) = match found {
                    _ if path.starts_with(&format!("/repos/{REPO}/releases")) => match &api_json {
                        Some(json) => ("200 OK\r\nContent-Type: application/json".to_owned(), &json[..]),
                        None => ("403 Forbidden".to_owned(), &[][..]),
                    },
                    _ if path == format!("/{REPO}/releases/latest") => {
                        (format!("302 Found\r\nLocation: http://x/{REPO}/releases/tag/{latest_tag}"), &[][..])
                    }
                    Some((_, _, body)) => ("200 OK".to_owned(), &body[..]),
                    None => ("404 Not Found".to_owned(), &[][..]),
                };
                asked.lock().expect("the list").push(path);
                let length = body.len();
                let _ = write!(stream, "HTTP/1.1 {head}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
                let _ = stream.write_all(body);
            }
        });
        (base, seen)
    }

    fn sum(bytes: &[u8]) -> Vec<u8> {
        let hex: String = Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
        format!("{hex}  tpui\n").into_bytes()
    }

    struct Folder(PathBuf);

    impl Folder {
        /// A folder with the old program in it.
        fn new(name: &str) -> (Self, Package) {
            let folder = std::env::temp_dir().join(format!("tpui-releases-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir(&folder).expect("a folder");
            let path = folder.join("app");
            std::fs::write(&path, "old").expect("the program");
            std::fs::set_permissions(&path, Permissions::from_mode(0o750)).expect("its mode");
            (Self(folder), Package::File { path, asset: "tpui" })
        }

        fn program(&self) -> String {
            std::fs::read_to_string(self.0.join("app")).expect("the program")
        }

        /// Everything in the folder but the state.
        fn names(&self) -> Vec<String> {
            let names = std::fs::read_dir(&self.0).expect("the folder");
            let names = names.map(|entry| entry.expect("an entry").file_name().into_string().expect("text"));
            names.filter(|name| name != "state").collect()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const NEW: &[u8] = b"#!/bin/sh\n[ \"$1\" = --version ]\n";

    #[test]
    fn a_new_release_replaces_the_program_once() {
        let (folder, package) = Folder::new("once");
        let (base, seen) = serve("v0.23.0-tp-7", vec![("tpui".into(), NEW.into()), ("tpui.sha256".into(), sum(NEW))]);
        let state = folder.0.join("state");
        let notes = Mutex::new(Vec::new());
        let run_check = |own, install| {
            check_with(&package, &base, own, env!("CARGO_PKG_VERSION"), &state, None, install, |status| {
                notes.lock().expect("notes").push(status);
            })
        };
        assert_eq!(run_check("v0.23.0-tp-7", true), Ok(CheckOutcome::UpToDate { tag: "v0.23.0-tp-7".into() }));
        assert_eq!(folder.program(), "old", "the same release");
        // Check-only reports availability without downloading or overwriting.
        assert_eq!(run_check("v0.23.0-tp-6", false), Ok(CheckOutcome::Available { tag: "v0.23.0-tp-7".into() }));
        assert_eq!(folder.program(), "old", "check-only leaves the file untouched");
        // Install downloads and swaps the executable.
        assert_eq!(run_check("v0.23.0-tp-6", true), Ok(CheckOutcome::Installed { tag: "v0.23.0-tp-7".into() }));
        assert_eq!(folder.program().as_bytes(), NEW);
        let mode = std::fs::metadata(folder.0.join("app")).expect("the program").permissions().mode();
        assert_eq!(mode & 0o777, 0o750);
        assert_eq!(folder.names(), ["app"]);
        assert_eq!(*notes.lock().expect("notes"), [ReleaseStatus::Downloading("v0.23.0-tp-7".to_owned())]);
        assert_eq!(run_check("v0.23.0-tp-6", true), Ok(CheckOutcome::UpToDate { tag: "v0.23.0-tp-7".into() }));
        let downloads = seen.lock().expect("the list").iter().filter(|path| path.ends_with("/tpui")).count();
        assert_eq!(downloads, 1);
    }

    #[test]
    fn a_bad_download_changes_nothing() {
        let broken = b"#!/bin/sh\nexit 1\n";
        for (name, files, why) in [
            ("sum", vec![("tpui".into(), NEW.into()), ("tpui.sha256".into(), sum(b"other"))], "SHA-256"),
            ("start", vec![("tpui".into(), broken.into()), ("tpui.sha256".into(), sum(broken))], "does not start"),
            ("missing", vec![("tpui".into(), NEW.into())], "404"),
        ] {
            let (folder, package) = Folder::new(name);
            let (base, _) = serve("v9", files);
            let notes = Mutex::new(Vec::new());
            let state = folder.0.join("state");
            let done = check_with(&package, &base, "v1", env!("CARGO_PKG_VERSION"), &state, None, true, |status| {
                notes.lock().expect("notes").push(status);
            });
            assert!(done.as_ref().is_err_and(|error| error.contains(why)), "{name}: {done:?}");
            assert_eq!(folder.program(), "old", "{name}");
            assert_eq!(folder.names(), ["app"], "{name}");
            let notes = notes.into_inner().expect("notes");
            let Some(ReleaseStatus::Failed(last)) = notes.last() else { panic!("{notes:?}") };
            assert!(last.starts_with("v9 is available") && last.contains(why), "{last}");
        }
    }

    #[test]
    fn a_release_that_did_not_start_here_stays_available() {
        let (folder, package) = Folder::new("skipped");
        let files = vec![("tpui".into(), NEW.into()), ("tpui.sha256".into(), sum(NEW))];
        let (base, seen) = serve("tpui-v1.1.0", files);
        let state = folder.0.join("state");
        let versions = Versions::for_test(state.join("versions"), folder.0.join("app"));
        let check = || check_with(&package, &base, "tpui-v1.0.0", env!("CARGO_PKG_VERSION"), &state, Some(&versions), true, |_| {});
        let tag = || "tpui-v1.1.0".to_owned();
        versions.skip_for_test("tpui-v1.1.0");
        assert_eq!(check(), Ok(CheckOutcome::Available { tag: tag() }));
        assert_eq!(folder.program(), "old");
        assert!(!seen.lock().expect("the list").iter().any(|path| path.ends_with("/tpui")), "no download");

        // Asked for by hand it is installed, and the version before it is there to go back to.
        versions.unskip();
        assert_eq!(check(), Ok(CheckOutcome::Installed { tag: tag() }));
        assert_eq!(folder.program().as_bytes(), NEW);
        assert_eq!(versions.pending_tag(), Some(tag()));
        assert!(state.join("versions/tpui-v1.0.0/app").is_file());
    }

    #[test]
    fn an_update_that_was_not_installed_is_not_pending() {
        let (folder, package) = Folder::new("not-pending");
        let broken = b"#!/bin/sh\nexit 1\n";
        let (base, _) = serve("tpui-v1.1.0", vec![("tpui".into(), broken.into()), ("tpui.sha256".into(), sum(broken))]);
        let state = folder.0.join("state");
        let versions = Versions::for_test(state.join("versions"), folder.0.join("app"));
        check_with(&package, &base, "tpui-v1.0.0", env!("CARGO_PKG_VERSION"), &state, Some(&versions), true, |_| {}).expect_err("a bad download");
        assert_eq!((folder.program().as_str(), versions.pending_tag()), ("old", None));
    }

    #[test]
    fn another_window_that_updates_is_left_alone() {
        let (folder, package) = Folder::new("lock");
        let (base, seen) = serve("v9", Vec::new());
        let state = folder.0.join("state");
        std::fs::create_dir(&state).expect("the state");
        let lock = File::create(state.join(LOCK)).expect("the lock");
        lock.lock().expect("locked");
        assert_eq!(check_with(&package, &base, "v1", env!("CARGO_PKG_VERSION"), &state, None, true, |_| panic!("no note")), Ok(CheckOutcome::Busy));
        assert_eq!(seen.lock().expect("the list").len(), 1);
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    #[test]
    fn linux_package_classification_distinguishes_standalone_and_tp_managed_appimages() {
        assert_eq!(
            Package::for_linux(false, Some(PathBuf::from("/home/me/Applications/tpui.AppImage")), None),
            Some(Package::File {
                path: PathBuf::from("/home/me/Applications/tpui.AppImage"),
                asset: "tpui-linux-x64.AppImage",
            })
        );
        assert_eq!(
            Package::for_linux(
                false,
                Some(PathBuf::from("/home/me/.local/opt/turbopaseo/paseo-1/tpui.AppImage")),
                None,
            ),
            None
        );
        assert_eq!(
            Package::for_linux(false, None, Some(PathBuf::from("/home/me/.local/opt/turbopaseo/paseo-1/tpui"))),
            None
        );
        assert_eq!(
            Package::for_linux(false, None, Some(PathBuf::from("/home/me/bin/tpui"))),
            Some(Package::File {
                path: PathBuf::from("/home/me/bin/tpui"),
                asset: "tpui-linux-x64",
            })
        );
        assert_eq!(Package::for_linux(true, None, None), Some(Package::Flatpak));
    }

    #[test]
    fn windows_package_classification_preserves_renamed_desktop_exe_and_skips_tp_prefix() {
        for name in ["tpui-windows-x64.exe", "TurboPaseo.exe", "TPUI.exe"] {
            let desktop_exe = PathBuf::from(format!("/Users/Alice/Desktop/{name}"));
            assert_eq!(
                Package::for_windows(Some(desktop_exe.clone())),
                Some(Package::File {
                    path: desktop_exe,
                    asset: "tpui-windows-x64.exe",
                })
            );
        }
        assert_eq!(
            Package::for_windows(Some(PathBuf::from(
                "/Users/Alice/.local/opt/turbopaseo/paseo-1/tpui.exe"
            ))),
            None
        );
        assert_eq!(Package::for_windows(None), None);
    }

    #[test]
    fn renamed_standalone_exe_updates_in_place_and_keeps_desktop_clean() {
        let root = std::env::temp_dir().join(format!("tpui-releases-renamed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let desktop = root.join("Desktop");
        let state = root.join("LocalAppData/tpui");
        std::fs::create_dir_all(&desktop).expect("desktop dir");
        let renamed = desktop.join("TurboPaseo.exe");
        std::fs::write(&renamed, "old").expect("old exe");
        std::fs::set_permissions(&renamed, Permissions::from_mode(0o750)).expect("mode");

        let package = Package::for_windows(Some(renamed.clone())).expect("standalone package");
        assert_eq!(
            package,
            Package::File {
                path: renamed.clone(),
                asset: "tpui-windows-x64.exe",
            }
        );
        let (base, _) = serve(
            "v0.23.0-tp-10",
            vec![
                ("tpui-windows-x64.exe".into(), NEW.into()),
                ("tpui-windows-x64.exe.sha256".into(), sum(NEW)),
            ],
        );
        assert_eq!(
            check_with(&package, &base, "v0.23.0-tp-9", env!("CARGO_PKG_VERSION"), &state, None, true, |_| {}),
            Ok(CheckOutcome::Installed { tag: "v0.23.0-tp-10".into() })
        );
        assert_eq!(std::fs::read(&renamed).expect("updated exe"), NEW);
        let entries: Vec<String> = std::fs::read_dir(&desktop)
            .expect("desktop")
            .map(|e| e.expect("entry").file_name().into_string().expect("name"))
            .collect();
        assert_eq!(entries, ["TurboPaseo.exe"], "Desktop must contain only the user's renamed executable");
        assert!(state.join(INSTALLED).exists(), "update state belongs in state_dir, not Desktop");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cleanup_old_retries_transient_av_locks_and_bounds_persistent_locks() {
        let root = std::env::temp_dir().join(format!("tpui-releases-cleanup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("folder");
        let exe = root.join("TurboPaseo.exe");
        let old0 = root.join(".TurboPaseo.exe.0.old");
        let old1 = root.join(".TurboPaseo.exe.1.old");
        std::fs::write(&exe, "new").unwrap();
        std::fs::write(&old0, "old0").unwrap();
        std::fs::write(&old1, "old1").unwrap();

        let mut attempts = 0usize;
        cleanup_old_with(&exe, Duration::from_millis(200), Duration::from_millis(5), |path| {
            attempts += 1;
            if attempts <= 2 {
                return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "av scan"));
            }
            std::fs::remove_file(path)
        });
        assert!(!old0.exists() && !old1.exists(), "both .old files should be removed after transient lock");
        assert!(attempts >= 4);

        // Persistent lock must stop cleanly once max_wait elapses.
        std::fs::write(&old0, "still running").unwrap();
        let mut locked_tries = 0usize;
        cleanup_old_with(&exe, Duration::from_millis(20), Duration::from_millis(5), |_| {
            locked_tries += 1;
            Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "in use"))
        });
        assert!(old0.exists() && locked_tries >= 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn mac_app_target_migrates_legacy_tpui_bundle_and_keeps_other_names() {
        assert_eq!(
            mac_app_target(Path::new("/Applications/TPUI.app")),
            PathBuf::from("/Applications/TurboPaseo.app")
        );
        assert_eq!(
            mac_app_target(Path::new("/Users/me/Applications/TPUI.app")),
            PathBuf::from("/Users/me/Applications/TurboPaseo.app")
        );
        assert_eq!(
            mac_app_target(Path::new("/Applications/TurboPaseo.app")),
            PathBuf::from("/Applications/TurboPaseo.app")
        );
        assert_eq!(
            mac_app_target(Path::new("/Applications/Custom.app")),
            PathBuf::from("/Applications/Custom.app")
        );
    }

    #[test]
    fn find_dmg_app_supports_turbopaseo_and_legacy_tpui_bundles() {
        let root = std::env::temp_dir().join(format!("tpui-releases-dmg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let legacy_disk = root.join("legacy");
        let new_disk = root.join("new");
        let both_disk = root.join("both");
        let empty_disk = root.join("empty");
        std::fs::create_dir_all(legacy_disk.join("TPUI.app")).unwrap();
        std::fs::create_dir_all(new_disk.join("TurboPaseo.app")).unwrap();
        std::fs::create_dir_all(both_disk.join("TPUI.app")).unwrap();
        std::fs::create_dir_all(both_disk.join("TurboPaseo.app")).unwrap();
        std::fs::create_dir_all(&empty_disk).unwrap();

        assert_eq!(find_dmg_app(&legacy_disk), Ok(legacy_disk.join("TPUI.app")));
        assert_eq!(find_dmg_app(&new_disk), Ok(new_disk.join("TurboPaseo.app")));
        assert_eq!(find_dmg_app(&both_disk), Ok(both_disk.join("TurboPaseo.app")));
        assert!(find_dmg_app(&empty_disk).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn install_staged_mac_bundle_migrates_legacy_app_and_syncs_record() {
        let root = std::env::temp_dir().join(format!("tpui-releases-mac-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let apps = root.join("Applications");
        let legacy = apps.join("TPUI.app");
        let target = apps.join("TurboPaseo.app");
        let stage = apps.join(".TurboPaseo.app.update");
        let staged = stage.join("TurboPaseo.app");
        std::fs::create_dir_all(legacy.join("Contents/MacOS")).unwrap();
        std::fs::write(legacy.join("Contents/MacOS/TPUI"), "old").unwrap();
        std::fs::create_dir_all(staged.join("Contents/MacOS")).unwrap();
        std::fs::write(staged.join("Contents/MacOS/TPUI"), "new").unwrap();

        let prefix = root.join("prefix");
        let opt = prefix.join("opt/turbopaseo");
        std::fs::create_dir_all(&opt).unwrap();
        std::fs::write(
            opt.join("tpui-macos.json"),
            serde_json::json!({
                "tag": "v0.23.0-tp-10",
                "sha256": "oldsum",
                "path": legacy.to_string_lossy(),
            })
            .to_string(),
        )
        .unwrap();

        install_staged_mac_bundle(&staged, &legacy, &target, |_, _| {
            panic!("swap_existing should not run when target does not yet exist")
        })
        .expect("migration succeeds");
        assert!(target.join("Contents/MacOS/TPUI").is_file());
        assert_eq!(std::fs::read_to_string(target.join("Contents/MacOS/TPUI")).unwrap(), "new");
        assert!(!legacy.exists(), "legacy TPUI.app should be removed after TurboPaseo.app is in place");

        sync_mac_record(&prefix, &legacy, &target, "v0.23.0-tp-11", "newsum");
        let record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(opt.join("tpui-macos.json")).unwrap()).unwrap();
        assert_eq!(record["tag"], "v0.23.0-tp-11");
        assert_eq!(record["sha256"], "newsum");
        assert_eq!(record["path"], target.to_string_lossy().as_ref());

        // Subsequent in-place update swaps with existing TurboPaseo.app and removes any leftover TPUI.app.
        std::fs::create_dir_all(legacy.join("Contents/MacOS")).unwrap();
        std::fs::create_dir_all(staged.join("Contents/MacOS")).unwrap();
        std::fs::write(staged.join("Contents/MacOS/TPUI"), "v3").unwrap();
        install_staged_mac_bundle(&staged, &target, &target, |from, to| {
            let tmp = root.join("swap-old");
            std::fs::rename(to, &tmp)?;
            std::fs::rename(from, to)?;
            std::fs::rename(&tmp, from)
        })
        .expect("in-place swap succeeds");
        assert_eq!(std::fs::read_to_string(target.join("Contents/MacOS/TPUI")).unwrap(), "v3");
        assert!(!legacy.exists(), "leftover TPUI.app should be cleaned up");

        // Record pointing to an unrelated path must be left untouched.
        let other_prefix = root.join("other-prefix");
        let other_opt = other_prefix.join("opt/turbopaseo");
        std::fs::create_dir_all(&other_opt).unwrap();
        std::fs::write(
            other_opt.join("tpui-macos.json"),
            r#"{"tag":"v1","sha256":"s1","path":"/Elsewhere/TPUI.app"}"#,
        )
        .unwrap();
        sync_mac_record(&other_prefix, &legacy, &target, "v2", "s2");
        let untouched: serde_json::Value =
            serde_json::from_slice(&std::fs::read(other_opt.join("tpui-macos.json")).unwrap()).unwrap();
        assert_eq!(untouched["path"], "/Elsewhere/TPUI.app");
        assert_eq!(untouched["tag"], "v1");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn tags_are_compared_by_their_numbers() {
        for (new, old) in [
            ("v0.23.0-tp-10", "v0.23.0-tp-6"),
            ("v0.23.0-tp-2", "v0.23.0"),
            ("v0.23.1", "v0.23.0-tp-6"),
            ("v0.23.0", "v0.22.4-14"),
            ("v0.0.1", "v0"),
            // Decoupled TPUI releases: legacy v0.23.0-tp-12 -> tpui-v1.0.0 -> tpui-v1.0.1
            ("tpui-v1.0.0", "v0.23.0-tp-12"),
            ("tpui-v1.0.1", "tpui-v1.0.0"),
            ("tpui-v1.0.0-1", "tpui-v1.0.0"),
            ("tpui-v0.23.2-1", "v0.23.0-tp-12"),
            // Daemon tags never override dedicated tpui-v* releases, even at the same semver.
            ("tpui-v1.0.0", "v1.0.0-tp-1"),
        ] {
            assert!(is_newer(new, old) && !is_newer(old, new), "{new} {old}");
        }
        assert!(!is_newer("v0.23.0-tp-6", "v0.23.0-tp-6"));
        assert!(!is_newer("tpui-v1.0.0", "tpui-v1.0.0"));
    }

    #[test]
    fn version_from_tag_strips_tpui_and_legacy_prefixes() {
        assert_eq!(version_from_tag("tpui-v1.0.0"), Some("1.0.0"));
        assert_eq!(version_from_tag("tpui-v1.0.1"), Some("1.0.1"));
        assert_eq!(version_from_tag("v0.23.0-tp-12"), Some("0.23.0-tp-12"));
        assert_eq!(version_from_tag("v1.0.0"), Some("1.0.0"));
        assert_eq!(version_from_tag(""), None);
        assert_eq!(version_from_tag("tpui-v"), None);
    }

    #[test]
    fn select_latest_ui_tag_handles_mixed_tracks_drafts_prereleases_and_missing_assets() {
        let releases = vec![
            ApiRelease {
                tag_name: "tpui-v1.0.2".into(),
                draft: true,
                prerelease: false,
                assets: vec![ApiAsset { name: "tpui-linux-x64.AppImage".into() }],
            },
            ApiRelease {
                tag_name: "tpui-v1.0.2-rc1".into(),
                draft: false,
                prerelease: true,
                assets: vec![ApiAsset { name: "tpui-linux-x64.AppImage".into() }],
            },
            ApiRelease {
                tag_name: "tpui-v1.0.1".into(),
                draft: false,
                prerelease: false,
                assets: vec![
                    ApiAsset { name: "tpui-linux-x64.AppImage".into() },
                    ApiAsset { name: "tpui-windows-x64.exe".into() },
                ],
            },
            ApiRelease {
                tag_name: "v0.23.1-tp-1".into(),
                draft: false,
                prerelease: false,
                assets: vec![
                    ApiAsset { name: "paseo-tp-linux-x64".into() },
                    ApiAsset { name: "tpui-linux-x64.AppImage".into() },
                    ApiAsset { name: "tpui-macos.dmg".into() },
                ],
            },
            ApiRelease {
                tag_name: "tpui-v1.0.0".into(),
                draft: false,
                prerelease: false,
                assets: vec![
                    ApiAsset { name: "tpui-linux-x64.AppImage".into() },
                    ApiAsset { name: "tpui-macos.dmg".into() },
                ],
            },
            ApiRelease {
                tag_name: "v0.23.0-tp-12".into(),
                draft: false,
                prerelease: false,
                assets: vec![
                    ApiAsset { name: "tpui-linux-x64.AppImage".into() },
                    ApiAsset { name: "tpui-macos.dmg".into() },
                    ApiAsset { name: "tpui-windows-x64.exe".into() },
                ],
            },
        ];

        // Linux AppImage picks newest non-draft/non-prerelease tpui-v1.0.1.
        assert_eq!(
            select_latest_ui_tag(&releases, "tpui-linux-x64.AppImage").as_deref(),
            Some("tpui-v1.0.1")
        );
        // macOS DMG is missing from tpui-v1.0.1, so it picks tpui-v1.0.0 over legacy v0.23.1-tp-1.
        assert_eq!(
            select_latest_ui_tag(&releases, "tpui-macos.dmg").as_deref(),
            Some("tpui-v1.0.0")
        );
        // Before any tpui-v* release exists, legacy v*-tp-* releases still resolve cleanly.
        let legacy_only = vec![releases[3].clone(), releases[5].clone()];
        assert_eq!(
            select_latest_ui_tag(&legacy_only, "tpui-linux-x64.AppImage").as_deref(),
            Some("v0.23.1-tp-1")
        );
    }

    #[test]
    fn upgrades_across_make_latest_false_tpui_releases_and_falls_back_on_api_error() {
        let (folder, package) = Folder::new("decoupled");
        let state = folder.0.join("state");
        let v100 = b"#!/bin/sh\n# 1.0.0\n[ \"$1\" = --version ]\n";
        let v101 = b"#!/bin/sh\n# 1.0.1\n[ \"$1\" = --version ]\n";

        // /releases/latest stays at v0.23.0-tp-12 while tpui-v1.0.0 is published with make_latest: false.
        let api_v100 = serde_json::json!([
            {
                "tag_name": "tpui-v1.0.0",
                "draft": false,
                "prerelease": false,
                "assets": [{ "name": "tpui" }, { "name": "tpui.sha256" }]
            },
            {
                "tag_name": "v0.23.0-tp-12",
                "draft": false,
                "prerelease": false,
                "assets": [{ "name": "tpui" }, { "name": "paseo-tp-linux-x64" }]
            }
        ])
        .to_string()
        .into_bytes();
        let (base_v100, _) = serve_custom(
            "v0.23.0-tp-12",
            Some(api_v100),
            vec![
                ("tpui-v1.0.0".into(), "tpui".into(), v100.into()),
                ("tpui-v1.0.0".into(), "tpui.sha256".into(), sum(v100)),
            ],
        );
        assert_eq!(
            check_with(&package, &base_v100, "v0.23.0-tp-12", "0.23.0", &state, None, true, |_| {}),
            Ok(CheckOutcome::Installed { tag: "tpui-v1.0.0".into() })
        );
        assert_eq!(folder.program().as_bytes(), v100);

        // Next release tpui-v1.0.1 upgrades cleanly from tpui-v1.0.0.
        let api_v101 = serde_json::json!([
            {
                "tag_name": "tpui-v1.0.1",
                "draft": false,
                "prerelease": false,
                "assets": [{ "name": "tpui" }, { "name": "tpui.sha256" }]
            },
            {
                "tag_name": "tpui-v1.0.0",
                "draft": false,
                "prerelease": false,
                "assets": [{ "name": "tpui" }]
            }
        ])
        .to_string()
        .into_bytes();
        let (base_v101, _) = serve_custom(
            "v0.23.0-tp-12",
            Some(api_v101),
            vec![
                ("tpui-v1.0.1".into(), "tpui".into(), v101.into()),
                ("tpui-v1.0.1".into(), "tpui.sha256".into(), sum(v101)),
            ],
        );
        assert_eq!(
            check_with(&package, &base_v101, "tpui-v1.0.0", env!("CARGO_PKG_VERSION"), &state, None, true, |_| {}),
            Ok(CheckOutcome::Installed { tag: "tpui-v1.0.1".into() })
        );
        assert_eq!(folder.program().as_bytes(), v101);

        // When the releases API is rate-limited (403), latest_tag_for_asset falls back to /releases/latest
        // without downgrading an already-installed tpui-v1.0.1 build.
        let (base_fallback, seen) = serve_custom("v0.23.0-tp-12", None, Vec::new());
        assert_eq!(latest_tag_for_asset(&base_fallback, "tpui"), Ok("v0.23.0-tp-12".into()));
        assert_eq!(
            check_with(&package, &base_fallback, "tpui-v1.0.1", env!("CARGO_PKG_VERSION"), &state, None, true, |_| {}),
            Ok(CheckOutcome::UpToDate { tag: "v0.23.0-tp-12".into() })
        );
        assert!(
            seen.lock().expect("requests").iter().any(|p| p == &format!("/{REPO}/releases/latest")),
            "expected fallback to /releases/latest"
        );
    }

    #[test]
    fn scripted_session_disables_release_watch() {
        assert_eq!(watch_own_tag(Some("v0.23.2-tp-8"), None, false), Some("v0.23.2-tp-8"));
        assert_eq!(watch_own_tag(Some("v0.23.2-tp-8"), None, true), None);
        assert_eq!(watch_own_tag(None, Some("http://127.0.0.1:9"), false), Some("v0"));
        assert_eq!(watch_own_tag(None, Some("http://127.0.0.1:9"), true), None);
        assert_eq!(watch_own_tag(Some(""), None, false), None);
        assert_eq!(watch_own_tag(None, None, false), None);
    }

    #[test]
    fn combined_release_compares_tpui_tag_against_pkg_version() {
        // A combined v0.23.2-tp-9 build at package version 1.1.11 must not downgrade or reinstall 1.1.11.
        assert!(!is_update_available("tpui-v1.1.11", "v0.23.2-tp-9", "1.1.11"));
        assert!(!is_update_available("tpui-v1.1.10", "v0.23.2-tp-9", "1.1.11"));
        assert!(is_update_available("tpui-v1.1.12", "v0.23.2-tp-9", "1.1.11"));
        assert!(is_update_available("tpui-v1.1.11-1", "v0.23.2-tp-9", "1.1.11"));
        assert!(!is_update_available("tpui-v1.1.11", "v0.23.2-tp-9", ""));

        // Dedicated tpui-v* and legacy v*-tp-* comparisons remain unchanged.
        assert!(is_update_available("tpui-v1.1.12", "tpui-v1.1.11", "1.1.11"));
        assert!(!is_update_available("tpui-v1.1.11", "tpui-v1.1.11", "1.1.11"));
        assert!(!is_update_available("v0.23.2-tp-10", "tpui-v1.1.11", "1.1.11"));
        assert!(is_update_available("v0.23.2-tp-9", "v0.23.2-tp-8", "1.1.11"));
        assert!(!is_update_available("v0.23.2-tp-8", "v0.23.2-tp-9", "1.1.11"));

        // Reverse direction helper used for skip-clearing in known_good.
        assert!(is_build_newer("v0.23.2-tp-9", "1.1.12", "tpui-v1.1.11"));
        assert!(!is_build_newer("v0.23.2-tp-9", "1.1.11", "tpui-v1.1.11"));
        assert!(!is_build_newer("v0.23.2-tp-9", "1.1.11", "tpui-v1.1.12"));
        assert!(!is_build_newer("v0.23.2-tp-9", "", "tpui-v1.1.11"));
        assert!(is_build_newer("tpui-v1.1.12", "1.1.12", "tpui-v1.1.11"));
        assert!(is_build_newer("v0.23.2-tp-9", "1.1.12", "v0.23.2-tp-8"));
    }

    #[test]
    fn combined_release_check_with_rejects_same_and_older_tpui_releases() {
        let (folder, package) = Folder::new("no-downgrade");
        let state = folder.0.join("state");
        let v112 = b"#!/bin/sh\n# 1.1.12\n[ \"$1\" = --version ]\n";

        let api_111 = serde_json::json!([
            {
                "tag_name": "tpui-v1.1.11",
                "draft": false,
                "prerelease": false,
                "assets": [{ "name": "tpui" }, { "name": "tpui.sha256" }]
            }
        ])
        .to_string()
        .into_bytes();
        let (base_111, _) = serve_custom(
            "tpui-v1.1.11",
            Some(api_111),
            vec![
                ("tpui-v1.1.11".into(), "tpui".into(), NEW.into()),
                ("tpui-v1.1.11".into(), "tpui.sha256".into(), sum(NEW)),
            ],
        );
        assert_eq!(
            check_with(&package, &base_111, "v0.23.2-tp-9", "1.1.11", &state, None, true, |_| {}),
            Ok(CheckOutcome::UpToDate { tag: "tpui-v1.1.11".into() })
        );
        assert_eq!(folder.program(), "old");

        let api_110 = serde_json::json!([
            {
                "tag_name": "tpui-v1.1.10",
                "draft": false,
                "prerelease": false,
                "assets": [{ "name": "tpui" }, { "name": "tpui.sha256" }]
            }
        ])
        .to_string()
        .into_bytes();
        let (base_110, _) = serve_custom("tpui-v1.1.10", Some(api_110), Vec::new());
        assert_eq!(
            check_with(&package, &base_110, "v0.23.2-tp-9", "1.1.11", &state, None, true, |_| {}),
            Ok(CheckOutcome::UpToDate { tag: "tpui-v1.1.10".into() })
        );
        assert_eq!(folder.program(), "old");

        let api_112 = serde_json::json!([
            {
                "tag_name": "tpui-v1.1.12",
                "draft": false,
                "prerelease": false,
                "assets": [{ "name": "tpui" }, { "name": "tpui.sha256" }]
            }
        ])
        .to_string()
        .into_bytes();
        let (base_112, _) = serve_custom(
            "tpui-v1.1.12",
            Some(api_112),
            vec![
                ("tpui-v1.1.12".into(), "tpui".into(), v112.into()),
                ("tpui-v1.1.12".into(), "tpui.sha256".into(), sum(v112)),
            ],
        );
        assert_eq!(
            check_with(&package, &base_112, "v0.23.2-tp-9", "1.1.11", &state, None, true, |_| {}),
            Ok(CheckOutcome::Installed { tag: "tpui-v1.1.12".into() })
        );
        assert_eq!(folder.program().as_bytes(), v112);
    }
}
