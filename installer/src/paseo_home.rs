//! The state folder of hexu and the Paseo home in it, shared with upstream Paseo.
//!
//! `~/.hexu/server/paseo` and `~/.paseo` are one folder under two names, so `hexu-server` and
//! upstream Paseo can take turns on the same sessions and workspaces. Whichever exists first is the
//! folder and the other links to it. It is one link to the whole folder: Paseo replaces files by
//! renaming over them, which would turn a link to a single file into a copy, and SQLite needs its log
//! beside the database. The shared `paseo.pid` also keeps two daemons from opening one database.

use crate::core_services;
use hexu_home_api::{
    ConflictProbe, HexuHomeEnv, HexuHomeLayout, HexuHomeService, HexuHomeSource, HomePlatform,
    HomeProbe, HomeSelection, PaseoHomeService, PreflightStatus,
};
use hexu_paseo_home_plugin::{paths as core_paths, policy as core_policy};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::{env, fs, io};

fn non_blank_os(value: &OsStr) -> Option<&OsStr> {
    let keep = match value.to_str() {
        Some(s) => core_paths::non_blank(Some(s)).is_some(),
        None => !value.is_empty(),
    };
    keep.then_some(value)
}

fn is_hexu_home_explicit(hexu_svc: &dyn HexuHomeService, raw_hexu: Option<&OsStr>) -> bool {
    match raw_hexu {
        Some(value) => match value.to_str() {
            Some(s) => hexu_svc.resolve_source(None, Some(s)).is_explicit(),
            None => !value.is_empty(),
        },
        None => hexu_svc.resolve_source(None, None).is_explicit(),
    }
}

/// An absolute path without `.` and `..`. Links stay as they are.
fn absolute(path: &Path, base: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in base.join(path).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// A path from a setting, where `~` is the folder of the user.
fn expand_with_cwd(dir: &Path, user: &Path, cwd: &Path) -> PathBuf {
    match dir.strip_prefix("~") {
        Ok(tail) => user.join(tail),
        Err(_) => absolute(dir, cwd),
    }
}

/// Classifies the `HEXU_HOME` root origin (`--home` > `HEXU_HOME` > `~/.hexu`)
/// through the bound `host.hexu-home` v1 service.
pub fn resolve_hexu_home_source(cli_home: Option<&str>, hexu_home: Option<&str>) -> HexuHomeSource {
    core_services::hexu_home().resolve_source(cli_home, hexu_home)
}

/// Resolves the canonical [`HexuHomeLayout`] (`hexu_home`, `bin_dir`, `plugins_dir`,
/// `skills_dir`, `config_dir`, `server_paseo_dir`, `legacy_paseo_dir`, `upstream_paseo_dir`)
/// from explicit [`HexuHomeEnv`] inputs through the bound `host.hexu-home` v1 service.
pub fn resolve_hexu_home_layout(inputs: &HexuHomeEnv<'_>) -> HexuHomeLayout {
    core_services::hexu_home().resolve_layout(inputs)
}

/// Resolves the canonical [`HexuHomeLayout`] for the current host platform from explicit
/// user home, working directory, CLI `--home`, `HEXU_HOME`, and `PASEO_HOME` inputs through
/// the bound `host.hexu-home` v1 service.
pub fn hexu_home_layout_with_inputs(
    user: &Path,
    cwd: &Path,
    cli_home: Option<&str>,
    hexu_home: Option<&str>,
    paseo_home: Option<&str>,
) -> HexuHomeLayout {
    let user_home = user.to_string_lossy();
    let cwd_str = cwd.to_string_lossy();
    resolve_hexu_home_layout(&HexuHomeEnv {
        platform: HomePlatform::current(),
        user_home: user_home.as_ref(),
        cwd: cwd_str.as_ref(),
        cli_home,
        hexu_home,
        paseo_home,
    })
}

/// Resolves the canonical [`HexuHomeLayout`] for `user` from the process environment
/// (`HEXU_HOME`, `PASEO_HOME`, and current working directory) through the bound
/// `host.hexu-home` v1 service.
pub fn hexu_home_layout(user: &Path) -> HexuHomeLayout {
    let cwd = env::current_dir().unwrap_or_default();
    let hexu_env = env::var("HEXU_HOME").ok();
    let paseo_env = env::var("PASEO_HOME").ok();
    hexu_home_layout_with_inputs(user, &cwd, None, hexu_env.as_deref(), paseo_env.as_deref())
}

pub(crate) fn hexu_home_with(
    hexu_svc: &dyn HexuHomeService,
    user: &Path,
    cwd: &Path,
    raw_hexu: Option<&OsStr>,
) -> PathBuf {
    if let (Some(user_str), Some(cwd_str)) = (user.to_str(), cwd.to_str())
        && raw_hexu.is_none_or(|v| v.to_str().is_some())
    {
        let resolved = hexu_svc.resolve_layout(&HexuHomeEnv {
            platform: HomePlatform::current(),
            user_home: user_str,
            cwd: cwd_str,
            cli_home: None,
            hexu_home: raw_hexu.and_then(|v| v.to_str()),
            paseo_home: None,
        });
        return PathBuf::from(resolved.hexu_home);
    }
    match raw_hexu.and_then(non_blank_os) {
        Some(dir) => expand_with_cwd(Path::new(dir), user, cwd),
        None => user.join(".hexu"),
    }
}

/// `HEXU_HOME`, or `.hexu` in the folder of the user.
pub fn hexu_home(user: &Path) -> PathBuf {
    let raw_hexu = env::var_os("HEXU_HOME");
    let cwd = env::current_dir().unwrap_or_default();
    hexu_home_with(core_services::hexu_home(), user, &cwd, raw_hexu.as_deref())
}

/// Returns whether `path` is a symlink or (on Windows) an NTFS directory junction.
pub fn is_link(path: &Path) -> bool {
    fs::read_link(path).is_ok()
}

/// Strips a Windows `\\?\` verbatim drive or UNC prefix returned by `fs::read_link`
/// for NTFS junctions while leaving volume GUID paths intact.
pub fn strip_verbatim_prefix_str(raw: &str) -> String {
    core_paths::strip_verbatim_prefix(raw).into_owned()
}

fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    match path.to_str() {
        Some(raw) => PathBuf::from(strip_verbatim_prefix_str(raw)),
        None => path.to_path_buf(),
    }
}

/// Normalizes a Windows path for junction target construction and case-insensitive comparison.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn normalize_windows_path(raw: &str) -> String {
    core_paths::normalize_windows_path(raw)
}

/// Compares two Windows paths ignoring verbatim `\\?\` prefixes, slash direction,
/// trailing backslashes, and ASCII casing.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn same_windows_path(a: &str, b: &str) -> bool {
    core_paths::same_windows_path(a, b)
}

/// Compares two filesystem paths, handling Windows junction normalization rules.
pub fn same_path(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        if let (Some(sa), Some(sb)) = (a.to_str(), b.to_str()) {
            return same_windows_path(sa, sb);
        }
    }
    a == b
}

/// Reads a symlink or Windows NTFS junction target with any verbatim `\\?\` drive prefix removed.
pub fn read_link_target(link: &Path) -> io::Result<PathBuf> {
    fs::read_link(link).map(|target| strip_verbatim_prefix(&target))
}

fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Whether both paths lead to one existing folder.
fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Where a link leads, one step only.
fn target(link: &Path) -> Option<PathBuf> {
    let target = read_link_target(link).ok()?;
    Some(absolute(&target, link.parent()?))
}

pub(crate) fn named_with(
    hexu_svc: &dyn HexuHomeService,
    paseo_svc: &dyn PaseoHomeService,
    user: &Path,
    cwd: &Path,
    raw_hexu: Option<&OsStr>,
    raw_paseo: Option<&OsStr>,
) -> Option<PathBuf> {
    let hexu_explicit = is_hexu_home_explicit(hexu_svc, raw_hexu);
    let paseo_value = raw_paseo.and_then(non_blank_os);
    if !core_policy::is_explicit_override(false, hexu_explicit, paseo_value.is_some(), false) {
        return None;
    }
    let paseo_raw = paseo_value?;
    let paseo_path = Path::new(paseo_raw);
    // Preserve `user.join(tail)` for `~` paths so `~/link/..` keeps symlink traversal intact.
    let dir = if paseo_path.strip_prefix("~").is_ok() {
        expand_with_cwd(paseo_path, user, cwd)
    } else {
        match (paseo_raw.to_str(), user.to_str(), cwd.to_str()) {
            (Some(s), Some(user_str), Some(cwd_str)) => PathBuf::from(
                core_paths::expand_and_resolve(HomePlatform::current(), s, user_str, cwd_str),
            ),
            _ => expand_with_cwd(paseo_path, user, cwd),
        }
    };
    let layout = Layout::new_with(hexu_svc, user, cwd, raw_hexu, raw_paseo);
    let matches_default = layout.is_default_with(paseo_svc, &dir);
    let has_override =
        core_policy::is_explicit_override(false, hexu_explicit, true, matches_default);
    let legacy = layout.legacy_dir();
    let selection = paseo_svc.resolve(layout.home_probe(has_override, legacy.is_some()));
    matches!(selection, HomeSelection::ExplicitOverride).then_some(dir)
}

/// The home that `PASEO_HOME` names. `HEXU_HOME` goes first. None if it names the default home, as
/// for an agent of either daemon, which inherits the variable.
pub fn named(user: &Path) -> Option<PathBuf> {
    let raw_hexu = env::var_os("HEXU_HOME");
    let raw_paseo = env::var_os("PASEO_HOME");
    let cwd = env::current_dir().unwrap_or_default();
    named_with(
        core_services::hexu_home(),
        core_services::paseo_home(),
        user,
        &cwd,
        raw_hexu.as_deref(),
        raw_paseo.as_deref(),
    )
}

/// The names of the Paseo home.
pub struct Layout {
    /// `~/.hexu/server/paseo`, the name that hexu uses and shows.
    pub home: PathBuf,
    /// `~/.paseo`, the name that upstream Paseo uses.
    pub upstream: PathBuf,
    /// `~/.hexu/paseo`, the link of hexu 1.1.10 and older. hexu-ui still follows it.
    legacy: PathBuf,
}

impl Layout {
    pub(crate) fn new_with(
        hexu_svc: &dyn HexuHomeService,
        user: &Path,
        cwd: &Path,
        raw_hexu: Option<&OsStr>,
        raw_paseo: Option<&OsStr>,
    ) -> Self {
        let hexu_explicit = is_hexu_home_explicit(hexu_svc, raw_hexu);
        if let (Some(user_str), Some(cwd_str)) = (user.to_str(), cwd.to_str())
            && raw_hexu.is_none_or(|v| v.to_str().is_some())
            && raw_paseo.is_none_or(|v| v.to_str().is_some())
        {
            let hexu_env = raw_hexu.and_then(|v| v.to_str());
            // With both variables set, `PASEO_HOME` is where upstream Paseo keeps its data.
            let paseo_env = if hexu_explicit {
                raw_paseo.and_then(|v| v.to_str())
            } else {
                None
            };
            let resolved = hexu_svc.resolve_layout(&HexuHomeEnv {
                platform: HomePlatform::current(),
                user_home: user_str,
                cwd: cwd_str,
                cli_home: None,
                hexu_home: hexu_env,
                paseo_home: paseo_env,
            });
            return Self::from_hexu_layout(&resolved);
        }

        let layout = Self::at(
            &hexu_home_with(hexu_svc, user, cwd, raw_hexu),
            user.join(".paseo"),
        );
        // With both variables set, `PASEO_HOME` is where upstream Paseo keeps its data.
        if hexu_explicit && let Some(dir) = raw_paseo.and_then(non_blank_os) {
            let dir = expand_with_cwd(Path::new(dir), user, cwd);
            if dir.starts_with(&layout.home) || layout.home.starts_with(&dir) {
                layout
            } else {
                Self {
                    upstream: dir,
                    ..layout
                }
            }
        } else {
            layout
        }
    }

    pub fn new(user: &Path) -> Self {
        let cwd = env::current_dir().unwrap_or_default();
        let raw_hexu = env::var_os("HEXU_HOME");
        let raw_paseo = env::var_os("PASEO_HOME");
        Self::new_with(
            core_services::hexu_home(),
            user,
            &cwd,
            raw_hexu.as_deref(),
            raw_paseo.as_deref(),
        )
    }

    /// Constructs a Paseo [`Layout`] from a canonical [`HexuHomeLayout`].
    pub fn from_hexu_layout(layout: &HexuHomeLayout) -> Self {
        Self {
            home: PathBuf::from(&layout.server_paseo_dir),
            upstream: PathBuf::from(&layout.upstream_paseo_dir),
            legacy: PathBuf::from(&layout.legacy_paseo_dir),
        }
    }

    fn at(hexu: &Path, upstream: PathBuf) -> Self {
        Self {
            home: hexu.join("server").join("paseo"),
            upstream,
            legacy: hexu.join("paseo"),
        }
    }

    fn home_probe(&self, has_override: bool, legacy_paseo_present: bool) -> HomeProbe {
        HomeProbe {
            has_override,
            server_paseo_present: exists(&self.home),
            legacy_paseo_present,
            upstream_present: self.upstream_present(),
        }
    }

    fn is_default_with(&self, paseo_svc: &dyn PaseoHomeService, dir: &Path) -> bool {
        let current = self.current_with(paseo_svc);
        same_path(dir, &self.home)
            || same_path(dir, &self.upstream)
                && (same_path(&current, dir) || same_dir(&current, dir))
    }

    /// Legacy `<hexu_home>/paseo` target or directory when it does not alias `home` or a gone `upstream`.
    fn legacy_dir(&self) -> Option<PathBuf> {
        let dir =
            target(&self.legacy).or_else(|| self.legacy.is_dir().then(|| self.legacy.clone()))?;
        let gone = same_path(&dir, &self.upstream)
            && (!exists(&dir) || target(&dir).is_some_and(|to| same_path(&to, &self.home)));
        (!gone && !same_path(&dir, &self.home)).then_some(dir)
    }

    fn upstream_present(&self) -> bool {
        exists(&self.upstream)
            && !same_path(&self.upstream, &self.home)
            && !target(&self.upstream).is_some_and(|to| same_path(&to, &self.home))
    }

    pub(crate) fn resolve_home_with(
        &self,
        paseo_svc: &dyn PaseoHomeService,
        override_dir: Option<PathBuf>,
    ) -> PathBuf {
        let legacy = self.legacy_dir();
        let selection =
            paseo_svc.resolve(self.home_probe(override_dir.is_some(), legacy.is_some()));
        match selection {
            HomeSelection::ExplicitOverride => override_dir
                .as_deref()
                .map_or_else(|| self.home.clone(), |dir| self.rebase(dir)),
            HomeSelection::ServerPaseo | HomeSelection::DefaultServerPaseo => self.home.clone(),
            HomeSelection::LegacyPaseo => legacy.unwrap_or_else(|| self.home.clone()),
            HomeSelection::UpstreamFallback => self.upstream.clone(),
        }
    }

    /// Resolves the active Paseo home through the bound `host.paseo-home` v1 policy service.
    pub fn resolve_home(&self, override_dir: Option<PathBuf>) -> PathBuf {
        self.resolve_home_with(core_services::paseo_home(), override_dir)
    }

    fn current_with(&self, paseo_svc: &dyn PaseoHomeService) -> PathBuf {
        self.resolve_home_with(paseo_svc, None)
    }

    /// The home to use now. Changes nothing.
    pub fn current(&self) -> PathBuf {
        self.current_with(core_services::paseo_home())
    }

    fn broken_home_link(&self) -> bool {
        exists(&self.home)
            && !self.home.is_dir()
            && !target(&self.home)
                .is_some_and(|dir| same_path(&dir, &self.upstream) && !exists(&dir))
    }

    pub(crate) fn preflight_with(
        &self,
        paseo_svc: &dyn PaseoHomeService,
        conflicting_writer_lock: bool,
        identity_mismatch: bool,
    ) -> PreflightStatus {
        let broken_legacy = !exists(&self.home) && self.legacy_dir().is_some_and(|d| !d.is_dir());
        paseo_svc.preflight(ConflictProbe {
            conflicting_writer_lock,
            broken_link: self.broken_home_link() || broken_legacy,
            split_homes: self.split(),
            identity_mismatch,
            needs_alias_link: !self.shared(),
        })
    }

    /// Evaluates preflight conflict status through the bound `host.paseo-home` v1 policy service.
    #[allow(dead_code)]
    pub fn preflight(
        &self,
        conflicting_writer_lock: bool,
        identity_mismatch: bool,
    ) -> PreflightStatus {
        self.preflight_with(
            core_services::paseo_home(),
            conflicting_writer_lock,
            identity_mismatch,
        )
    }

    pub(crate) fn link_with(&self, paseo_svc: &dyn PaseoHomeService) -> io::Result<bool> {
        let legacy = self.legacy_dir();
        let selection = paseo_svc.resolve(self.home_probe(false, legacy.is_some()));
        let new = !matches!(selection, HomeSelection::ServerPaseo);
        match selection {
            HomeSelection::LegacyPaseo | HomeSelection::UpstreamFallback => {
                let dir = match selection {
                    HomeSelection::LegacyPaseo => legacy.unwrap_or_else(|| self.home.clone()),
                    _ => self.upstream.clone(),
                };
                let preflight = paseo_svc.preflight(ConflictProbe {
                    broken_link: !dir.is_dir(),
                    needs_alias_link: true,
                    ..ConflictProbe::default()
                });
                if preflight.is_blocking() {
                    return Err(missing(&self.home, &dir));
                }
                private_dir(self.home.parent().unwrap_or(&self.home))?;
                link_once(&dir, &self.home)?;
            }
            HomeSelection::DefaultServerPaseo => private_dir(&self.home)?,
            HomeSelection::ServerPaseo if !self.home.is_dir() => match target(&self.home) {
                Some(dir) if same_path(&dir, &self.upstream) && !exists(&dir) => private_dir(&dir)?,
                Some(dir) => {
                    let preflight = paseo_svc.preflight(ConflictProbe {
                        broken_link: true,
                        ..ConflictProbe::default()
                    });
                    debug_assert!(preflight.is_blocking());
                    return Err(missing(&self.home, &dir));
                }
                None => {
                    return Err(io::Error::new(
                        io::ErrorKind::NotFound,
                        format!("{} is not a folder or a link to one", self.home.display()),
                    ));
                }
            },
            HomeSelection::ServerPaseo | HomeSelection::ExplicitOverride => {}
        }
        if !exists(&self.upstream) {
            private_dir(self.upstream.parent().unwrap_or(&self.upstream))?;
            link_once(&self.home, &self.upstream)?;
        }
        Ok(new)
    }

    /// Makes `home` and `upstream` one folder. Returns whether `home` is new.
    ///
    /// Two folders that both hold data stay as they are, see `split`. Fails with `NotFound` if a link
    /// leads to a folder that is gone, such as one on a drive that is not connected: starting a daemon
    /// there would begin an empty home.
    pub fn link(&self) -> io::Result<bool> {
        self.link_with(core_services::paseo_home())
    }

    /// Whether `home` and `upstream` are one folder.
    pub fn shared(&self) -> bool {
        same_dir(&self.home, &self.upstream)
    }

    /// Whether `home` and `upstream` are two folders, so the daemons see different sessions.
    pub fn split(&self) -> bool {
        self.home.is_dir() && self.upstream.is_dir() && !self.shared()
    }

    /// `path` below `home` if it uses another name of that folder. Other links stay as they are.
    pub fn rebase(&self, path: &Path) -> PathBuf {
        for name in [&self.upstream, &self.legacy] {
            if let Ok(rest) = path.strip_prefix(name)
                && same_dir(name, &self.home)
            {
                // An empty `rest` would add a separator.
                return if rest.as_os_str().is_empty() {
                    self.home.clone()
                } else {
                    self.home.join(rest)
                };
            }
        }
        path.to_path_buf()
    }

    /// The other names of the folder that is the home now.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn aliases(&self) -> Vec<PathBuf> {
        let current = self.current();
        [&self.upstream, &self.legacy]
            .into_iter()
            .filter(|name| same_dir(name, &current))
            .cloned()
            .collect()
    }

    /// Whether the folder itself is at `upstream`, and `home` links to it.
    pub fn movable(&self) -> bool {
        is_link(&self.home) && !is_link(&self.upstream) && self.shared()
    }

    /// Moves the folder from `upstream` to `home` and leaves a link. No daemon may use it. If this is
    /// interrupted, `link` completes it.
    pub fn relocate(&self) -> io::Result<()> {
        if !self.movable() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} is not a folder that can move", self.upstream.display()),
            ));
        }
        unlink_dir(&self.home)?;
        let moved = fs::rename(&self.upstream, &self.home).and_then(|()| {
            link_dir(&self.home, &self.upstream).inspect_err(|_| {
                let _ = fs::rename(&self.home, &self.upstream);
            })
        });
        if moved.is_err() && !exists(&self.home) {
            let _ = link_dir(&self.upstream, &self.home);
        }
        moved
    }
}

fn missing(link: &Path, dir: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!(
            "{} leads to {}, which is not a folder",
            link.display(),
            dir.display()
        ),
    )
}

/// Creates a link unless another hexu was faster.
fn link_once(target: &Path, link: &Path) -> io::Result<()> {
    match link_dir(target, link) {
        Err(_) if link.is_dir() => Ok(()),
        done => done,
    }
}

/// Removes a link to a folder, not the folder.
fn unlink_dir(link: &Path) -> io::Result<()> {
    if cfg!(windows) {
        fs::remove_dir(link)
    } else {
        fs::remove_file(link)
    }
}

fn private_dir(path: &Path) -> io::Result<()> {
    if path.is_dir() {
        return Ok(());
    }
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

/// Builds a Win32 `REPARSE_DATA_BUFFER` payload for `FSCTL_SET_REPARSE_POINT`
/// using `IO_REPARSE_TAG_MOUNT_POINT` (`0xA000_0003`) to create an NTFS directory junction.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn build_junction_reparse_buffer(target: &str) -> io::Result<Vec<u8>> {
    core_paths::build_junction_reparse_buffer(target)
}

#[cfg(unix)]
fn link_dir(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn create_junction(target: &Path, link: &Path) -> io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    const FILE_SHARE_DELETE: u32 = 0x0000_0004;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
    const INVALID_HANDLE_VALUE: *mut c_void = -1isize as *mut c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *const c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: *mut c_void,
        ) -> *mut c_void;
        fn DeviceIoControl(
            h_device: *mut c_void,
            dw_io_control_code: u32,
            lp_in_buffer: *const c_void,
            n_in_buffer_size: u32,
            lp_out_buffer: *mut c_void,
            n_out_buffer_size: u32,
            lp_bytes_returned: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    struct HandleGuard(*mut c_void);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    let abs_target = absolute(target, &env::current_dir().unwrap_or_default());
    let target_str = abs_target.to_str().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "junction target is not valid Unicode: {}",
                abs_target.display()
            ),
        )
    })?;
    let reparse_buf = build_junction_reparse_buffer(target_str)?;

    fs::create_dir(link)?;

    let wide_link: Vec<u16> = link
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let handle = unsafe {
        CreateFileW(
            wide_link.as_ptr(),
            GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            ptr::null_mut(),
        )
    };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        let err = io::Error::last_os_error();
        let _ = fs::remove_dir(link);
        return Err(err);
    }

    let result = {
        let _guard = HandleGuard(handle);
        let mut bytes_returned: u32 = 0;
        let ok = unsafe {
            DeviceIoControl(
                handle,
                FSCTL_SET_REPARSE_POINT,
                reparse_buf.as_ptr().cast(),
                reparse_buf.len() as u32,
                ptr::null_mut(),
                0,
                &mut bytes_returned,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    };

    if let Err(err) = result {
        let _ = fs::remove_dir(link);
        return Err(err);
    }
    Ok(())
}

/// Windows allows symbolic links only to administrators and in developer mode, while NTFS
/// directory junctions work for standard unprivileged users without console flashing.
#[cfg(windows)]
fn link_dir(target: &Path, link: &Path) -> io::Result<()> {
    if link.symlink_metadata().is_ok()
        && read_link_target(link).is_ok_and(|existing| same_path(&existing, target))
    {
        return Ok(());
    }
    match create_junction(target, link) {
        Ok(()) => Ok(()),
        Err(junction_err) => {
            std::os::windows::fs::symlink_dir(target, link).map_err(|_| junction_err)
        }
    }
}

#[cfg(not(any(unix, windows)))]
fn link_dir(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(name: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("hexu-home-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    // Without the variables: in an agent's shell `PASEO_HOME` is the home of a live daemon.
    fn layout(user: &Path) -> Layout {
        Layout::at(&user.join(".hexu"), user.join(".paseo"))
    }

    const FILES: [&str; 5] = [
        "paseo.db",
        "config.json",
        "daemon-keypair.json",
        "hosts.json",
        "plugins/demo/index.server.ts",
    ];

    fn write_all(home: &Path, text: &str) {
        fs::create_dir_all(home.join("plugins/demo")).unwrap();
        for name in FILES {
            // As Paseo writes its files: replaced by a rename.
            fs::write(home.join("next"), text).unwrap();
            fs::rename(home.join("next"), home.join(name)).unwrap();
        }
    }

    fn assert_all(home: &Path, text: &str) {
        for name in FILES {
            assert_eq!(fs::read_to_string(home.join(name)).unwrap(), text, "{name}");
        }
    }

    /// Both daemons write in turn, each through the home it is started with.
    fn take_turns(layout: &Layout) {
        for turn in ["hexu-server", "paseo", "hexu-server again"] {
            let (writer, reader) = if turn == "paseo" {
                (&layout.upstream, &layout.home)
            } else {
                (&layout.home, &layout.upstream)
            };
            write_all(writer, turn);
            assert_all(reader, turn);
            assert!(!layout.link().unwrap(), "a later start changes nothing");
        }
        assert!(layout.shared() && !layout.split());
    }

    #[test]
    fn a_fresh_home_is_shared_with_a_later_paseo() {
        let user = user("fresh");
        let layout = layout(&user);
        assert_eq!(layout.current(), user.join(".hexu/server/paseo"));
        assert!(!user.join(".hexu").exists(), "reading creates nothing");
        assert!(layout.link().unwrap());
        assert!(!is_link(&layout.home) && is_link(&layout.upstream));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for dir in [
                &layout.home,
                &user.join(".hexu/server"),
                &user.join(".hexu"),
            ] {
                assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
            }
        }
        take_turns(&layout);
        assert!(!layout.movable());
        fs::remove_dir_all(user).unwrap();
    }

    #[test]
    fn an_existing_paseo_home_stays_and_can_move_later() {
        let user = user("existing");
        let layout = layout(&user);
        write_all(&layout.upstream, "sessions");
        assert_eq!(layout.current(), layout.upstream, "not linked yet");
        assert!(layout.link().unwrap());
        assert!(is_link(&layout.home) && !is_link(&layout.upstream));
        assert_eq!(layout.current(), layout.home, "the link is not followed");
        assert_all(&layout.home, "sessions");
        let plugin = Path::new("plugins/demo");
        assert_eq!(layout.rebase(&layout.upstream), layout.home);
        assert_eq!(
            layout.rebase(&layout.upstream.join(plugin)),
            layout.home.join(plugin)
        );
        assert_eq!(layout.rebase(&user.join("other")), user.join("other"));
        take_turns(&layout);

        assert!(layout.movable());
        write_all(&layout.home, "sessions");
        layout.relocate().unwrap();
        assert!(!is_link(&layout.home) && is_link(&layout.upstream));
        assert_all(&layout.home, "sessions");
        assert!(layout.relocate().is_err(), "only once");
        take_turns(&layout);
        fs::remove_dir_all(user).unwrap();
    }

    #[test]
    fn an_interrupted_move_is_completed() {
        let user = user("interrupted");
        let layout = layout(&user);
        // `relocate` stopped before it left a link.
        write_all(&layout.home, "sessions");
        assert!(!layout.link().unwrap());
        assert_all(&layout.upstream, "sessions");
        fs::remove_dir_all(user).unwrap();
    }

    #[test]
    fn the_link_of_an_older_hexu_keeps_its_home() {
        let user = user("legacy");
        let layout = layout(&user);
        fs::create_dir_all(user.join(".hexu")).unwrap();
        write_all(&user.join("drive"), "sessions");
        link_dir(&user.join("drive"), &layout.legacy).unwrap();
        assert_eq!(layout.current(), user.join("drive"));
        assert!(layout.link().unwrap());
        assert_eq!(target(&layout.home).unwrap(), user.join("drive"));
        assert!(is_link(&layout.legacy), "hexu-ui follows it");
        assert_eq!(
            layout.rebase(&layout.legacy.join("plugins")),
            layout.home.join("plugins")
        );
        take_turns(&layout);
        fs::remove_dir_all(&user).unwrap();

        // A folder in place of the link was a home of its own.
        fs::create_dir_all(&layout.legacy).unwrap();
        write_all(&layout.upstream, "of upstream");
        assert!(layout.link().unwrap());
        write_all(&layout.home, "of hexu");
        assert_all(&layout.legacy, "of hexu");
        assert_all(&layout.upstream, "of upstream");
        assert!(layout.split());
        assert_eq!(layout.rebase(&layout.upstream), layout.upstream);
        fs::remove_dir_all(user).unwrap();
    }

    #[test]
    fn a_link_must_lead_somewhere() {
        let user = user("gone");
        let layout = layout(&user);
        fs::create_dir_all(user.join(".hexu/server")).unwrap();
        fs::create_dir(user.join("drive")).unwrap();
        link_dir(&user.join("drive"), &layout.legacy).unwrap();
        fs::remove_dir(user.join("drive")).unwrap();
        assert_eq!(layout.link().unwrap_err().kind(), io::ErrorKind::NotFound);
        unlink_dir(&layout.legacy).unwrap();
        fs::create_dir(user.join("drive")).unwrap();
        link_dir(&user.join("drive"), &layout.home).unwrap();
        fs::remove_dir(user.join("drive")).unwrap();
        assert_eq!(layout.link().unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(
            !user.join("drive").exists(),
            "no empty home on a missing drive"
        );

        // A `~/.paseo` that was deleted starts again, whichever name was the folder.
        unlink_dir(&layout.home).unwrap();
        fs::create_dir(&layout.upstream).unwrap();
        assert!(layout.link().unwrap());
        fs::remove_dir(&layout.upstream).unwrap();
        assert!(!layout.link().unwrap());
        take_turns(&layout);
        unlink_dir(&layout.home).unwrap();
        fs::remove_dir_all(&layout.upstream).unwrap();
        assert!(layout.link().unwrap());
        fs::remove_dir_all(&layout.home).unwrap();
        assert!(layout.link().unwrap(), "only the upstream link is left");
        take_turns(&layout);
        fs::remove_dir_all(user).unwrap();
    }

    fn decode_utf16le(bytes: &[u8]) -> String {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16(&units).unwrap()
    }

    #[test]
    fn junction_reparse_buffer_encodes_mount_point_structure() {
        let buf = build_junction_reparse_buffer(r"C:/Users/Jane & !Bob%/.paseo/").unwrap();
        assert!(buf.len() >= 16);

        let tag = u32::from_le_bytes(buf[0..4].try_into().unwrap());
        let data_len = u16::from_le_bytes(buf[4..6].try_into().unwrap()) as usize;
        let reserved = u16::from_le_bytes(buf[6..8].try_into().unwrap());
        let sub_offset = u16::from_le_bytes(buf[8..10].try_into().unwrap()) as usize;
        let sub_len = u16::from_le_bytes(buf[10..12].try_into().unwrap()) as usize;
        let print_offset = u16::from_le_bytes(buf[12..14].try_into().unwrap()) as usize;
        let print_len = u16::from_le_bytes(buf[14..16].try_into().unwrap()) as usize;

        assert_eq!(tag, 0xA000_0003);
        assert_eq!(reserved, 0);
        assert_eq!(buf.len(), 8 + data_len);
        assert_eq!(sub_offset, 0);

        let path_buf = &buf[16..];
        assert_eq!(
            decode_utf16le(&path_buf[sub_offset..sub_offset + sub_len]),
            r"\??\C:\Users\Jane & !Bob%\.paseo"
        );
        // Trailing NUL terminator after substitute name.
        assert_eq!(
            &path_buf[sub_offset + sub_len..sub_offset + sub_len + 2],
            &[0, 0]
        );
        assert_eq!(print_offset, sub_offset + sub_len + 2);
        assert_eq!(
            decode_utf16le(&path_buf[print_offset..print_offset + print_len]),
            r"C:\Users\Jane & !Bob%\.paseo"
        );
        // Trailing NUL terminator after print name.
        assert_eq!(
            &path_buf[print_offset + print_len..print_offset + print_len + 2],
            &[0, 0]
        );
        assert_eq!(print_offset + print_len + 2, path_buf.len());

        // Drive root retains trailing backslash and verbatim prefixes normalize cleanly.
        let root_buf = build_junction_reparse_buffer(r"\\?\D:\").unwrap();
        let root_sub_len = u16::from_le_bytes(root_buf[10..12].try_into().unwrap()) as usize;
        let root_print_off = u16::from_le_bytes(root_buf[12..14].try_into().unwrap()) as usize;
        let root_print_len = u16::from_le_bytes(root_buf[14..16].try_into().unwrap()) as usize;
        assert_eq!(decode_utf16le(&root_buf[16..16 + root_sub_len]), r"\??\D:\");
        assert_eq!(
            decode_utf16le(&root_buf[16 + root_print_off..16 + root_print_off + root_print_len]),
            r"D:\"
        );

        // Rejects empty, relative, and oversized paths.
        assert_eq!(
            build_junction_reparse_buffer("").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            build_junction_reparse_buffer(r"..\.paseo")
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        let huge = format!(r"C:\{}", "a".repeat(9000));
        assert_eq!(
            build_junction_reparse_buffer(&huge).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    #[test]
    fn windows_junction_target_normalization_and_idempotent_matching() {
        assert_eq!(
            strip_verbatim_prefix_str(r"\\?\C:\Users\Alice\.paseo"),
            r"C:\Users\Alice\.paseo"
        );
        assert_eq!(
            strip_verbatim_prefix_str(r"\\?\UNC\fileserver\homes\alice\.paseo"),
            r"\\fileserver\homes\alice\.paseo"
        );
        assert_eq!(
            strip_verbatim_prefix_str(r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\.paseo"),
            r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\.paseo"
        );
        assert_eq!(
            strip_verbatim_prefix_str("/home/alice/.paseo"),
            "/home/alice/.paseo"
        );

        assert!(same_windows_path(
            r"\\?\C:\Users\Alice\.paseo\",
            r"c:/users/alice/.paseo"
        ));
        assert!(same_windows_path(r"\\?\D:\", r"d:/"));
        assert!(!same_windows_path(
            r"C:\Users\Alice\.paseo",
            r"C:\Users\Bob\.paseo"
        ));
    }

    #[test]
    fn hexu_home_layout_resolution_delegates_through_bound_service() {
        let default_unix = resolve_hexu_home_layout(&HexuHomeEnv::new(
            HomePlatform::Unix,
            "/home/alice",
            "/work",
        ));
        assert_eq!(default_unix.source, HexuHomeSource::DefaultUserHome);
        assert_eq!(default_unix.hexu_home, "/home/alice/.hexu");
        assert_eq!(default_unix.bin_dir, "/home/alice/.hexu/bin");
        assert_eq!(default_unix.plugins_dir, "/home/alice/.hexu/plugins");
        assert_eq!(default_unix.skills_dir, "/home/alice/.hexu/skills");
        assert_eq!(default_unix.config_dir, "/home/alice/.hexu/config");
        assert_eq!(
            default_unix.server_paseo_dir,
            "/home/alice/.hexu/server/paseo"
        );
        assert_eq!(default_unix.legacy_paseo_dir, "/home/alice/.hexu/paseo");
        assert_eq!(default_unix.upstream_paseo_dir, "/home/alice/.paseo");

        let from_layout = Layout::from_hexu_layout(&default_unix);
        assert_eq!(
            from_layout.home,
            PathBuf::from("/home/alice/.hexu/server/paseo")
        );
        assert_eq!(from_layout.upstream, PathBuf::from("/home/alice/.paseo"));
        assert_eq!(from_layout.legacy, PathBuf::from("/home/alice/.hexu/paseo"));

        // `HEXU_HOME` with disjoint `PASEO_HOME` preserves upstream Paseo home.
        let env_override = resolve_hexu_home_layout(&HexuHomeEnv {
            platform: HomePlatform::Unix,
            user_home: "/home/alice",
            cwd: "/work",
            cli_home: Some(" \t "),
            hexu_home: Some("~/custom-hexu"),
            paseo_home: Some("/srv/upstream-paseo"),
        });
        assert_eq!(env_override.source, HexuHomeSource::HexuHomeEnv);
        assert_eq!(env_override.hexu_home, "/home/alice/custom-hexu");
        assert_eq!(env_override.bin_dir, "/home/alice/custom-hexu/bin");
        assert_eq!(env_override.plugins_dir, "/home/alice/custom-hexu/plugins");
        assert_eq!(env_override.skills_dir, "/home/alice/custom-hexu/skills");
        assert_eq!(env_override.config_dir, "/home/alice/custom-hexu/config");
        assert_eq!(
            env_override.server_paseo_dir,
            "/home/alice/custom-hexu/server/paseo"
        );
        assert_eq!(
            env_override.legacy_paseo_dir,
            "/home/alice/custom-hexu/paseo"
        );
        assert_eq!(env_override.upstream_paseo_dir, "/srv/upstream-paseo");

        // Overlapping `PASEO_HOME` inside `server_paseo_dir` reverts upstream to `~/.paseo`.
        let overlapping = resolve_hexu_home_layout(&HexuHomeEnv {
            platform: HomePlatform::Unix,
            user_home: "/home/alice",
            cwd: "/work",
            cli_home: Some("/opt/hexu-cli"),
            hexu_home: Some("/ignored/env"),
            paseo_home: Some("/opt/hexu-cli/server/paseo/nested"),
        });
        assert_eq!(overlapping.source, HexuHomeSource::CliOverride);
        assert_eq!(overlapping.hexu_home, "/opt/hexu-cli");
        assert_eq!(overlapping.server_paseo_dir, "/opt/hexu-cli/server/paseo");
        assert_eq!(overlapping.upstream_paseo_dir, "/home/alice/.paseo");

        // Windows path conventions resolve all canonical subdirectories cleanly.
        let win_layout = resolve_hexu_home_layout(&HexuHomeEnv {
            platform: HomePlatform::Windows,
            user_home: r"C:\Users\Alice",
            cwd: r"D:\work",
            cli_home: None,
            hexu_home: Some(r"~\hexu-home"),
            paseo_home: Some(r"E:\paseo-data"),
        });
        assert_eq!(win_layout.source, HexuHomeSource::HexuHomeEnv);
        assert_eq!(win_layout.hexu_home, r"C:\Users\Alice\hexu-home");
        assert_eq!(win_layout.bin_dir, r"C:\Users\Alice\hexu-home\bin");
        assert_eq!(win_layout.plugins_dir, r"C:\Users\Alice\hexu-home\plugins");
        assert_eq!(win_layout.skills_dir, r"C:\Users\Alice\hexu-home\skills");
        assert_eq!(win_layout.config_dir, r"C:\Users\Alice\hexu-home\config");
        assert_eq!(
            win_layout.server_paseo_dir,
            r"C:\Users\Alice\hexu-home\server\paseo"
        );
        assert_eq!(
            win_layout.legacy_paseo_dir,
            r"C:\Users\Alice\hexu-home\paseo"
        );
        assert_eq!(win_layout.upstream_paseo_dir, r"E:\paseo-data");

        // Source classification precedence matches layout resolution.
        assert_eq!(
            resolve_hexu_home_source(Some("/cli"), Some("/env")),
            HexuHomeSource::CliOverride
        );
        assert_eq!(
            resolve_hexu_home_source(Some("  "), Some("/env")),
            HexuHomeSource::HexuHomeEnv
        );
        assert_eq!(
            resolve_hexu_home_source(None, Some("")),
            HexuHomeSource::DefaultUserHome
        );

        // Host-platform helper and env-reading helper produce complete layouts.
        let host_user = user("hexu-layout");
        let explicit = hexu_home_layout_with_inputs(&host_user, &host_user, None, None, None);
        assert_eq!(explicit.source, HexuHomeSource::DefaultUserHome);
        assert_eq!(PathBuf::from(&explicit.hexu_home), host_user.join(".hexu"));
        assert_eq!(
            PathBuf::from(&explicit.bin_dir),
            host_user.join(".hexu").join("bin")
        );
        assert_eq!(
            PathBuf::from(&explicit.plugins_dir),
            host_user.join(".hexu").join("plugins")
        );
        assert_eq!(
            PathBuf::from(&explicit.skills_dir),
            host_user.join(".hexu").join("skills")
        );
        assert_eq!(
            PathBuf::from(&explicit.config_dir),
            host_user.join(".hexu").join("config")
        );
        assert_eq!(
            PathBuf::from(&explicit.server_paseo_dir),
            host_user.join(".hexu").join("server").join("paseo")
        );
        assert_eq!(
            PathBuf::from(&explicit.legacy_paseo_dir),
            host_user.join(".hexu").join("paseo")
        );
        assert_eq!(
            PathBuf::from(&explicit.upstream_paseo_dir),
            host_user.join(".paseo")
        );

        let process_layout = hexu_home_layout(&host_user);
        let root = PathBuf::from(&process_layout.hexu_home);
        assert_eq!(PathBuf::from(&process_layout.bin_dir), root.join("bin"));
        assert_eq!(
            PathBuf::from(&process_layout.plugins_dir),
            root.join("plugins")
        );
        assert_eq!(
            PathBuf::from(&process_layout.skills_dir),
            root.join("skills")
        );
        assert_eq!(
            PathBuf::from(&process_layout.config_dir),
            root.join("config")
        );
        assert_eq!(
            PathBuf::from(&process_layout.server_paseo_dir),
            root.join("server").join("paseo")
        );
        assert_eq!(
            PathBuf::from(&process_layout.legacy_paseo_dir),
            root.join("paseo")
        );
        fs::remove_dir_all(host_user).unwrap();
    }

    #[test]
    fn named_and_layout_env_precedence_reuse_core_home_services() {
        let host_user = user("named-precedence");
        let cwd = host_user.join("work");
        fs::create_dir_all(&cwd).unwrap();
        let hexu_svc = core_services::hexu_home();
        let paseo_svc = core_services::paseo_home();

        // Blank env values behave identically to unset.
        assert_eq!(
            hexu_home_with(hexu_svc, &host_user, &cwd, Some(OsStr::new(" \t "))),
            host_user.join(".hexu")
        );
        assert_eq!(
            named_with(
                hexu_svc,
                paseo_svc,
                &host_user,
                &cwd,
                Some(OsStr::new("  ")),
                Some(OsStr::new(" \t ")),
            ),
            None
        );

        // Non-blank HEXU_HOME suppresses PASEO_HOME override and sets upstream when disjoint.
        let both = Layout::new_with(
            hexu_svc,
            &host_user,
            &cwd,
            Some(OsStr::new("~/custom-hexu")),
            Some(OsStr::new("rel-paseo")),
        );
        assert_eq!(both.home, host_user.join("custom-hexu/server/paseo"));
        assert_eq!(both.upstream, cwd.join("rel-paseo"));
        assert_eq!(
            named_with(
                hexu_svc,
                paseo_svc,
                &host_user,
                &cwd,
                Some(OsStr::new("~/custom-hexu")),
                Some(OsStr::new("rel-paseo")),
            ),
            None
        );

        // Fresh home: `PASEO_HOME=~/.hexu/server/paseo` is default, while `~/.paseo` and custom
        // directories (including nested subdirs under `server/paseo`) are explicit overrides.
        assert_eq!(
            named_with(
                hexu_svc,
                paseo_svc,
                &host_user,
                &cwd,
                None,
                Some(OsStr::new("~/.hexu/server/paseo")),
            ),
            None
        );
        // `~/..` paths keep `..` uncollapsed so symlink traversal matches previous `named` behavior.
        let external = user("named-symlink-target");
        let nested = external.join("nested");
        let sibling = external.join("sibling");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir_all(&sibling).unwrap();
        fs::write(sibling.join("marker"), "via-symlink").unwrap();
        fs::create_dir_all(host_user.join("sibling")).unwrap();
        fs::write(host_user.join("sibling/marker"), "lexical").unwrap();
        link_dir(&nested, &host_user.join("link")).unwrap();
        let traversed = named_with(
            hexu_svc,
            paseo_svc,
            &host_user,
            &cwd,
            None,
            Some(OsStr::new("~/link/../sibling")),
        );
        assert_eq!(traversed, Some(host_user.join("link/../sibling")));
        #[cfg(unix)]
        {
            let resolved = traversed.unwrap();
            assert_eq!(
                resolved.canonicalize().unwrap(),
                sibling.canonicalize().unwrap()
            );
            assert_eq!(
                fs::read_to_string(resolved.join("marker")).unwrap(),
                "via-symlink"
            );
        }
        fs::remove_dir_all(external).unwrap();
        assert_eq!(
            named_with(
                hexu_svc,
                paseo_svc,
                &host_user,
                &cwd,
                None,
                Some(OsStr::new("~/.paseo")),
            ),
            Some(host_user.join(".paseo"))
        );
        assert_eq!(
            named_with(
                hexu_svc,
                paseo_svc,
                &host_user,
                &cwd,
                None,
                Some(OsStr::new("~/.hexu/server/paseo/nested")),
            ),
            Some(host_user.join(".hexu/server/paseo/nested"))
        );
        assert_eq!(
            named_with(
                hexu_svc,
                paseo_svc,
                &host_user,
                &cwd,
                Some(OsStr::new("   ")),
                Some(OsStr::new("custom/paseo")),
            ),
            Some(cwd.join("custom/paseo"))
        );

        // Existing upstream home makes `PASEO_HOME=~/.paseo` match the active default.
        let layout = Layout::new_with(hexu_svc, &host_user, &cwd, None, None);
        fs::create_dir_all(&layout.upstream).unwrap();
        assert_eq!(
            named_with(
                hexu_svc,
                paseo_svc,
                &host_user,
                &cwd,
                None,
                Some(OsStr::new("~/.paseo")),
            ),
            None
        );

        // Shared linked home also treats `PASEO_HOME=~/.paseo` as default.
        assert!(layout.link().unwrap());
        assert_eq!(
            named_with(
                hexu_svc,
                paseo_svc,
                &host_user,
                &cwd,
                None,
                Some(OsStr::new("~/.paseo")),
            ),
            None
        );

        // Legacy link pointing to upstream (without `server/paseo`) also treats `~/.paseo` as default.
        unlink_dir(&layout.home).unwrap();
        link_dir(&layout.upstream, &layout.legacy).unwrap();
        assert_eq!(
            named_with(
                hexu_svc,
                paseo_svc,
                &host_user,
                &cwd,
                None,
                Some(OsStr::new("~/.paseo")),
            ),
            None
        );

        // Split real directories treat `PASEO_HOME=~/.paseo` as an explicit non-default override.
        unlink_dir(&layout.legacy).unwrap();
        fs::create_dir_all(&layout.home).unwrap();
        assert!(layout.split());
        assert_eq!(
            named_with(
                hexu_svc,
                paseo_svc,
                &host_user,
                &cwd,
                None,
                Some(OsStr::new("~/.paseo")),
            ),
            Some(layout.upstream.clone())
        );

        fs::remove_dir_all(host_user).unwrap();
    }

    #[test]
    fn preflight_reports_ready_needs_link_split_broken_and_conflict_precedence() {
        let host_user = user("preflight");
        let layout = layout(&host_user);

        assert_eq!(layout.preflight(false, false), PreflightStatus::NeedsLink);
        assert_eq!(
            layout.preflight(true, false),
            PreflightStatus::RefuseConflictingWriter
        );
        assert_eq!(
            layout.preflight(false, true),
            PreflightStatus::RefuseIdentityMismatch
        );

        // Split real dirs refuse with RefuseSplitHome unless a conflicting writer wins.
        fs::create_dir_all(&layout.home).unwrap();
        fs::create_dir_all(&layout.upstream).unwrap();
        assert_eq!(
            layout.preflight(false, false),
            PreflightStatus::RefuseSplitHome
        );
        assert_eq!(
            layout.preflight(true, true),
            PreflightStatus::RefuseConflictingWriter
        );

        // Linked shared home is Ready.
        fs::remove_dir_all(&layout.home).unwrap();
        assert!(layout.link().unwrap());
        assert_eq!(layout.preflight(false, false), PreflightStatus::Ready);

        // Broken home symlink refuses with RefuseBrokenLink.
        unlink_dir(&layout.home).unwrap();
        fs::create_dir(host_user.join("missing")).unwrap();
        link_dir(&host_user.join("missing"), &layout.home).unwrap();
        fs::remove_dir(host_user.join("missing")).unwrap();
        assert_eq!(
            layout.preflight(false, false),
            PreflightStatus::RefuseBrokenLink
        );

        fs::remove_dir_all(host_user).unwrap();
    }
}
