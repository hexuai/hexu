pub mod fs_ops;
pub mod linux_system;
pub mod net;
mod trust;
pub mod win_system;

#[cfg(target_os = "linux")]
pub mod gui_linux;
#[cfg(target_os = "linux")]
pub mod gui_renderer;
#[cfg(windows)]
pub mod gui_windows;

use fs_ops::{EXE, InstallerError, PrefixLock, Result};
use net::{DiscoveredReleases, DownloadProgress, Net, ReleaseTarget};
use serde_json::Value as Json;
use std::{
    env, fs,
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub yes: bool,
    pub headless: bool,
    pub no_launch: bool,
    pub dir: Option<PathBuf>,
    pub show_help: bool,
    pub show_version: bool,
}

impl Args {
    pub fn parse<I, S>(iter: I) -> Result<Self>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut args = Self::default();
        let mut it = iter.into_iter();
        while let Some(raw) = it.next() {
            let arg = raw.as_ref();
            match arg {
                "-y" | "--yes" => args.yes = true,
                "--headless" => args.headless = true,
                "--no-launch" => args.no_launch = true,
                "-h" | "--help" => args.show_help = true,
                "-V" | "--version" => args.show_version = true,
                "--dir" => {
                    let value = it
                        .next()
                        .filter(|value| !value.as_ref().starts_with('-'))
                        .ok_or_else(|| {
                            let example = if cfg!(windows) {
                                "example: hexu-installer --dir C:\\Users\\you\\.local"
                            } else {
                                "example: hexu-installer --dir ~/.local"
                            };
                            InstallerError::new("usage", "--dir requires a directory path")
                                .hint(example)
                        })?;
                    let value = value.as_ref().trim();
                    if value.is_empty() {
                        return Err(InstallerError::new("usage", "--dir cannot be empty"));
                    }
                    args.dir = Some(PathBuf::from(value));
                }
                _ if arg.starts_with("--dir=") => {
                    let value = arg["--dir=".len()..].trim();
                    if value.is_empty() {
                        return Err(InstallerError::new("usage", "--dir cannot be empty"));
                    }
                    args.dir = Some(PathBuf::from(value));
                }
                other => {
                    return Err(
                        InstallerError::new("usage", format!("unknown option: {other}"))
                            .hint("run hexu-installer --help for usage"),
                    );
                }
            }
        }
        Ok(args)
    }

    pub fn wants_console(&self) -> bool {
        self.yes
            || self.headless
            || self.show_help
            || self.show_version
            || !(cfg!(windows) || cfg!(target_os = "linux"))
    }
}

pub fn help_text() -> String {
    let default_dir = fs_ops::default_prefix();
    format!(
        "hexu-installer {VERSION}\n\
A blazingly fast home for all your coding agents.\n\n\
USAGE\n\
  hexu-installer [options]\n\n\
OPTIONS\n\
  -y, --yes         Install without prompting (headless console mode)\n\
      --headless    Run in console mode instead of opening the installer window\n\
      --no-launch   Do not launch hexu after installation\n\
      --dir <path>  Install prefix (default: {})\n\
  -V, --version     Print version and exit\n\
  -h, --help        Print this help text and exit\n\n\
ENVIRONMENT\n\
  HEXU_PREFIX       Override the default install prefix\n\
  HEXU_GITHUB       Override the GitHub base URL for releases\n",
        default_dir.display()
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Component {
    Cli,
    Ui,
    Daemon,
    Integration,
}

impl Component {
    pub const ALL: [Self; 4] = [Self::Cli, Self::Ui, Self::Daemon, Self::Integration];

    pub const fn index(self) -> usize {
        match self {
            Self::Cli => 0,
            Self::Ui => 1,
            Self::Daemon => 2,
            Self::Integration => 3,
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Cli => "hexu command line tool",
            Self::Ui => "hexu-ui desktop app",
            Self::Daemon => "hexu-server background service",
            #[cfg(target_os = "linux")]
            Self::Integration => "PATH, desktop entry and skills",
            #[cfg(not(target_os = "linux"))]
            Self::Integration => "PATH, Start Menu shortcut and skills",
        }
    }
}

#[cfg(target_os = "linux")]
pub const WELCOME_ITEMS: [(&str, &str); 4] = [
    ("hexu", "Command line tool in bin"),
    ("hexu-ui", "Native desktop app"),
    ("hexu-server", "Background service and systemd user unit"),
    ("Setup", "User PATH, desktop entry, icons and skills"),
];

#[cfg(not(target_os = "linux"))]
pub const WELCOME_ITEMS: [(&str, &str); 4] = [
    ("hexu", "Command line tool in bin"),
    ("hexu-ui", "Native desktop app"),
    ("hexu-server", "Background service when published for Windows"),
    ("Setup", "User PATH, Start Menu shortcut and bundled skills"),
];

pub fn done_summary_rows(outcome: &InstallOutcome) -> Vec<(&'static str, String)> {
    let mut rows: Vec<(&'static str, String)> = vec![("hexu CLI", outcome.hexu_tag.clone())];
    if let Some(tag) = &outcome.ui_tag {
        rows.push(("hexu-ui", tag.clone()));
    }
    if let Some(tag) = &outcome.daemon_tag {
        rows.push(("hexu-server", tag.clone()));
    }
    rows.push(("User PATH", outcome.user_path.description().into()));
    if outcome.shortcut_path.is_some() {
        #[cfg(target_os = "linux")]
        rows.push(("Desktop entry", "Created with icons".into()));
        #[cfg(not(target_os = "linux"))]
        rows.push(("Start Menu", "Shortcut created".into()));
    }
    #[cfg(target_os = "linux")]
    if outcome.url_handlers_registered {
        rows.push(("URL handler", "hexu:// registered".into()));
    }
    rows
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstallOptions {
    pub install_ui: bool,
    pub install_daemon: bool,
    pub install_integration: bool,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            install_ui: true,
            install_daemon: true,
            install_integration: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepStatus {
    Pending,
    Active(String),
    Verifying,
    Done(String),
    Skipped(String),
    Failed(String),
}

#[derive(Clone, Debug)]
pub enum ProgressEvent {
    Headline(String),
    OverallPercent(f32),
    Transfer {
        downloaded: u64,
        total: Option<u64>,
        bytes_per_sec: f64,
    },
    ClearTransfer,
    Step {
        component: Component,
        status: StepStatus,
    },
}

#[derive(Clone, Debug)]
pub struct InstallConfig {
    pub prefix: PathBuf,
    pub paseo_home: PathBuf,
    pub skip_system_integration: bool,
    pub timeout_secs: u64,
}

impl InstallConfig {
    pub fn from_args(args: &Args) -> Self {
        let prefix = args
            .dir
            .as_deref()
            .map(fs_ops::resolve_path)
            .unwrap_or_else(fs_ops::default_prefix);
        let skip_system = cfg!(test)
            || fs_ops::env_non_empty("HEXU_INSTALLER_NO_SYSTEM").as_deref() == Some("1");
        Self {
            prefix,
            paseo_home: fs_ops::default_paseo_home(),
            skip_system_integration: skip_system,
            timeout_secs: 30,
        }
    }

    pub fn bin_dir(&self) -> PathBuf {
        self.prefix.join("bin")
    }

    pub fn opt_dir(&self) -> PathBuf {
        self.prefix.join("opt").join("hexu")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserPathStatus {
    Added,
    AlreadyPresent,
    Skipped,
    Failed,
}

impl UserPathStatus {
    fn description(self) -> &'static str {
        match self {
            Self::Added => "Added. Open a new terminal to use hexu.",
            Self::AlreadyPresent => "Already configured",
            Self::Skipped => "Skipped",
            Self::Failed => "Could not update PATH",
        }
    }
}

#[derive(Clone, Debug)]
pub struct InstallOutcome {
    pub prefix: PathBuf,
    pub bin_dir: PathBuf,
    pub hexu_exe: PathBuf,
    pub hexu_tag: String,
    pub ui_exe: Option<PathBuf>,
    pub ui_tag: Option<String>,
    pub daemon_exe: Option<PathBuf>,
    pub daemon_tag: Option<String>,
    pub user_path: UserPathStatus,
    pub shortcut_path: Option<PathBuf>,
    pub url_handlers_registered: bool,
    pub warnings: Vec<String>,
}

pub fn format_bytes(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const KIB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= MIB {
        format!("{:.1} MB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_transfer(downloaded: u64, total: Option<u64>, bytes_per_sec: f64) -> String {
    let size = match total {
        Some(total) if total > 0 => format!("{} / {}", format_bytes(downloaded), format_bytes(total)),
        _ => format_bytes(downloaded),
    };
    if bytes_per_sec >= 1024.0 {
        format!("{size}  ({}/s)", format_bytes(bytes_per_sec as u64))
    } else {
        size
    }
}

fn check_cancelled(cancelled: &AtomicBool) -> Result {
    if cancelled.load(Ordering::Relaxed) {
        Err(InstallerError::cancelled())
    } else {
        Ok(())
    }
}

fn version_output(program: &Path, timeout_secs: u64) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.arg("--version");
    for key in [
        "APPIMAGE",
        "APPDIR",
        "ARGV0",
        "OWD",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "WAYLAND_SOCKET",
    ] {
        cmd.env_remove(key);
    }
    let output = fs_ops::run_command(&mut cmd, timeout_secs).ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn start_probe_hint(include_arch: bool) -> &'static str {
    if cfg!(windows) {
        if include_arch {
            "antivirus software may be blocking it: allow it or wait a moment, then retry (hexu needs 64-bit Windows)"
        } else {
            "antivirus software may be blocking it: allow it or wait a moment, then retry"
        }
    } else {
        "check that the install folder is executable (not mounted noexec) and that required system libraries are present, then retry"
    }
}

fn probe_version(program: &Path) -> bool {
    version_output(program, 30).is_some()
}

fn installed_cli_tag(program: &Path) -> Option<String> {
    if !program.is_file() {
        return None;
    }
    let version = version_output(program, 5)?;
    let tag = format!("hexu-v{}", version.strip_prefix("hexu-v").unwrap_or(&version));
    net::is_hexu_tag(&tag).then_some(tag)
}

fn emit_download_progress(
    component: Component,
    base_pct: f32,
    span_pct: f32,
    progress: DownloadProgress,
    on_event: &mut impl FnMut(ProgressEvent),
) {
    let frac = match progress.total {
        Some(total) if total > 0 => (progress.downloaded as f32 / total as f32).clamp(0.0, 1.0),
        _ => 0.35,
    };
    on_event(ProgressEvent::OverallPercent(base_pct + span_pct * frac));
    on_event(ProgressEvent::Transfer {
        downloaded: progress.downloaded,
        total: progress.total,
        bytes_per_sec: progress.bytes_per_sec,
    });
    let detail = match progress.total {
        Some(total) if total > 0 => {
            let pct = ((progress.downloaded as f64 / total as f64) * 100.0).round() as u64;
            format!("Downloading {pct}%")
        }
        _ => format!("Downloading {}", format_bytes(progress.downloaded)),
    };
    on_event(ProgressEvent::Step {
        component,
        status: StepStatus::Active(detail),
    });
}

fn install_cli(
    net: Net,
    target: Option<ReleaseTarget>,
    bin_dir: &Path,
    cancelled: &AtomicBool,
    on_event: &mut impl FnMut(ProgressEvent),
) -> Result<(PathBuf, String)> {
    check_cancelled(cancelled)?;
    let dest = bin_dir.join(format!("hexu{EXE}"));
    if let Some(tag) = installed_cli_tag(&dest)
        && target.as_ref().is_none_or(|target| net::tag_rank(&tag) > net::tag_rank(&target.tag))
    {
        on_event(ProgressEvent::Step {
            component: Component::Cli,
            status: StepStatus::Done(format!("Keeping {tag}")),
        });
        on_event(ProgressEvent::OverallPercent(0.30));
        return Ok((dest, tag));
    }
    let target = target.ok_or_else(|| {
        InstallerError::new(
            "not_found",
            format!("no release found for {}", net::hexu_asset()),
        )
        .hint("check https://github.com/hexuai/hexu-cli/releases and retry later")
    })?;
    on_event(ProgressEvent::Headline(format!(
        "Downloading {}",
        target.asset
    )));
    on_event(ProgressEvent::Step {
        component: Component::Cli,
        status: StepStatus::Active("Fetching checksum".into()),
    });
    let expected = net.fetch_checksum(&target.repo, &target.tag, &target.asset)?;

    fs_ops::mkdir(bin_dir)?;
    let stage = tempfile::tempdir_in(bin_dir)?;
    let staged = stage.path().join(format!("hexu{EXE}"));
    net.download_verified(
        &target.repo,
        &target.tag,
        &target.asset,
        &expected,
        &staged,
        cancelled,
        |p| emit_download_progress(Component::Cli, 0.05, 0.25, p, on_event),
    )?;

    on_event(ProgressEvent::ClearTransfer);
    on_event(ProgressEvent::Step {
        component: Component::Cli,
        status: StepStatus::Verifying,
    });
    if net::sha256_file(&staged)? != expected {
        return Err(InstallerError::new(
            "checksum",
            format!("SHA-256 verification failed for {}", target.asset),
        ));
    }
    if !probe_version(&staged) {
        return Err(InstallerError::new(
            "io",
            format!("downloaded {} did not start", target.asset),
        )
        .hint(start_probe_hint(true)));
    }

    fs_ops::replace_executable(&staged, &dest)?;
    on_event(ProgressEvent::Step {
        component: Component::Cli,
        status: StepStatus::Done(target.tag.clone()),
    });
    on_event(ProgressEvent::OverallPercent(0.30));
    Ok((dest, target.tag))
}

fn download_ui_staged(
    net: Net,
    target: &ReleaseTarget,
    stage_dir: &Path,
    stored_name: &str,
    cancelled: &AtomicBool,
    on_event: &mut impl FnMut(ProgressEvent),
) -> Result<PathBuf> {
    check_cancelled(cancelled)?;
    on_event(ProgressEvent::Headline(format!(
        "Downloading {}",
        target.asset
    )));
    on_event(ProgressEvent::Step {
        component: Component::Ui,
        status: StepStatus::Active("Fetching checksum".into()),
    });
    let expected = net.fetch_checksum(&target.repo, &target.tag, &target.asset)?;

    let staged = stage_dir.join(stored_name);
    net.download_verified(
        &target.repo,
        &target.tag,
        &target.asset,
        &expected,
        &staged,
        cancelled,
        |p| emit_download_progress(Component::Ui, 0.30, 0.30, p, on_event),
    )?;

    on_event(ProgressEvent::ClearTransfer);
    on_event(ProgressEvent::Step {
        component: Component::Ui,
        status: StepStatus::Verifying,
    });
    if net::sha256_file(&staged)? != expected {
        return Err(InstallerError::new(
            "checksum",
            format!("SHA-256 verification failed for {}", target.asset),
        ));
    }
    if !probe_version(&staged) {
        return Err(InstallerError::new(
            "io",
            format!("downloaded {} did not start", target.asset),
        )
        .hint(start_probe_hint(false)));
    }

    on_event(ProgressEvent::Step {
        component: Component::Ui,
        status: StepStatus::Done(target.tag.clone()),
    });
    on_event(ProgressEvent::OverallPercent(0.60));
    Ok(staged)
}

fn activate_release(
    opt_dir: &Path,
    bin_dir: &Path,
    paseo_home: &Path,
    release_name: &str,
    daemon_tag: &str,
    warnings: &mut Vec<String>,
) -> Result<PathBuf> {
    let cur = opt_dir.join("current");
    if let Some(prev) = fs_ops::read_tag(&cur)
        .or_else(|| {
            #[cfg(unix)]
            {
                fs::read_link(&cur)
                    .ok()
                    .and_then(|p| p.into_os_string().into_string().ok())
            }
            #[cfg(not(unix))]
            {
                None
            }
        })
        .filter(|s| !s.is_empty() && s != release_name)
    {
        fs_ops::write_private(&opt_dir.join("previous"), format!("{prev}\n"))?;
    }

    #[cfg(windows)]
    fs_ops::write_private(&cur, format!("{release_name}\n"))?;
    #[cfg(unix)]
    fs_ops::atomic_symlink(Path::new(release_name), &cur)?;

    fs_ops::write_private(&opt_dir.join("release"), format!("{daemon_tag}\n"))?;

    let active_dir = if cfg!(windows) {
        opt_dir.join(release_name)
    } else {
        opt_dir.join("current")
    };
    let daemon_bin = fs_ops::release_bin(&active_dir).ok_or_else(|| {
        InstallerError::new("not_found", "installed release has no daemon binary")
    })?;

    let preserve_paseo = fs_ops::preserve_existing_paseo(paseo_home);
    for name in ["hexu-server", "hexud", "paseo"] {
        let link = fs_ops::link_path(bin_dir, name);
        // The former name. An existing launcher of hexu follows updates, as in hexu-cli.
        if name == "hexud"
            && fs_ops::launcher_target(opt_dir, bin_dir, name).is_none_or(|t| t.as_os_str().is_empty())
        {
            continue;
        }
        if fs_ops::is_foreign_launcher(opt_dir, bin_dir, name) {
            warnings.push(format!(
                "left existing {} untouched (not managed by hexu)",
                link.display()
            ));
            continue;
        }
        if name == "paseo" && preserve_paseo && link.symlink_metadata().is_err() {
            continue;
        }
        fs_ops::create_launcher(&daemon_bin, &link)?;
    }

    Ok(daemon_bin)
}

fn active_release_dir(opt_dir: &Path) -> Option<PathBuf> {
    let current = opt_dir.join("current");
    #[cfg(windows)]
    let release = PathBuf::from(fs_ops::read_tag(current)?);
    #[cfg(unix)]
    let release = fs::read_link(&current).ok()?;
    if release.file_name() != Some(release.as_os_str()) {
        return None;
    }
    #[cfg(windows)]
    let current = opt_dir.join(release);
    Some(current)
}

fn active_gateway(opt_dir: &Path) -> Option<(PathBuf, Option<String>)> {
    let current = active_release_dir(opt_dir)?;
    let binary = fs_ops::release_bin(&current)?;
    let tag = fs_ops::read_tag(current.join(".hexu-tag"))
        .or_else(|| fs_ops::read_tag(opt_dir.join("release")));
    Some((binary, tag))
}

struct DesktopApp {
    executable: PathBuf,
    stored: &'static str,
    tag: Option<String>,
    downloaded: bool,
}

impl DesktopApp {
    fn place(&self, dir: &Path) -> Result<PathBuf> {
        let dest = dir.join(self.stored);
        if self.downloaded {
            fs_ops::replace_executable(&self.executable, &dest)?;
        } else {
            // The current app also belongs to the release kept for rollback.
            fs::copy(&self.executable, &dest)?;
        }
        let receipt = dir.join(".hexu-ui-tag");
        if let Some(tag) = &self.tag {
            fs_ops::write_private(&receipt, format!("{tag}\n"))?;
        } else if receipt.exists() {
            fs::remove_file(receipt)?;
        }
        Ok(dest)
    }
}

fn prepare_desktop(
    net: Net,
    target: Option<ReleaseTarget>,
    opt_dir: &Path,
    stage_dir: &Path,
    cancelled: &AtomicBool,
    on_event: &mut impl FnMut(ProgressEvent),
) -> Result<Option<DesktopApp>> {
    let stored = net::ui_asset()
        .map(|(_, stored)| stored)
        .filter(|stored| !stored.ends_with(".app"));
    let installed = stored.and_then(|stored| {
        let executable = active_release_dir(opt_dir)
            .into_iter()
            .chain([opt_dir.join("hexu-ui")])
            .map(|dir| dir.join(stored))
            .find(|exe| exe.is_file())?;
        let tag = fs_ops::read_tag(executable.with_file_name(".hexu-ui-tag"))
            .filter(|tag| net::safe_tag(tag) && net::is_ui_tag(tag));
        Some(DesktopApp {
            executable,
            stored,
            tag,
            downloaded: false,
        })
    });
    if let (Some(target), Some(stored)) = (target, stored)
        && installed
            .as_ref()
            .and_then(|app| app.tag.as_deref())
            .is_none_or(|tag| net::tag_rank(tag) <= net::tag_rank(&target.tag))
    {
        let executable = download_ui_staged(net, &target, stage_dir, stored, cancelled, on_event)?;
        return Ok(Some(DesktopApp {
            executable,
            stored,
            tag: Some(target.tag),
            downloaded: true,
        }));
    }

    let status = if let Some(app) = &installed {
        StepStatus::Done(app.tag.as_ref().map_or_else(
            || "Keeping installed desktop app".into(),
            |tag| format!("Keeping {tag}"),
        ))
    } else {
        StepStatus::Skipped("No desktop build for this platform".into())
    };
    on_event(ProgressEvent::Step { component: Component::Ui, status });
    on_event(ProgressEvent::OverallPercent(0.60));
    Ok(installed)
}

fn install_daemon_and_place_ui(
    net: Net,
    daemon_target: Option<&ReleaseTarget>,
    desktop: Option<&DesktopApp>,
    config: &InstallConfig,
    cancelled: &AtomicBool,
    warnings: &mut Vec<String>,
    on_event: &mut impl FnMut(ProgressEvent),
) -> Result<(Option<PathBuf>, Option<String>, Option<PathBuf>)> {
    let opt_dir = config.opt_dir();
    let bin_dir = config.bin_dir();
    fs_ops::mkdir(&opt_dir)?;
    check_cancelled(cancelled)?;

    let kept = active_gateway(&opt_dir).filter(|(_, tag)| {
        daemon_target.is_none_or(|target| {
            tag.as_deref().is_some_and(|installed| {
                net::safe_tag(installed)
                    && net::is_server_tag(installed)
                    && net::tag_rank(installed) > net::tag_rank(&target.tag)
            })
        })
    });
    let (Some(daemon_target), None) = (daemon_target, &kept) else {
        let (daemon_bin, daemon_tag, status) = if let Some((binary, tag)) = kept {
            let detail = tag.as_ref().map_or_else(
                || "Keeping installed gateway".into(),
                |tag| format!("Keeping {tag}"),
            );
            (Some(binary), tag, StepStatus::Done(detail))
        } else {
            warnings.push(
                "No daemon release is published for this platform yet. Run `hexu install` when a build is available.".into(),
            );
            (None, None, StepStatus::Skipped("No build for this platform".into()))
        };
        on_event(ProgressEvent::Step {
            component: Component::Daemon,
            status,
        });
        let ui_dir = daemon_bin
            .as_deref()
            .and_then(Path::parent)
            .map_or_else(|| opt_dir.join("hexu-ui"), Path::to_path_buf);
        let ui_installed = match desktop {
            Some(app) if app.downloaded => Some(app.place(&ui_dir)?),
            Some(app) => Some(app.executable.clone()),
            None => None,
        };
        if let Some(path) = &ui_installed {
            link_ui_launcher(&opt_dir, &bin_dir, path, warnings)?;
        }
        on_event(ProgressEvent::OverallPercent(0.85));
        return Ok((daemon_bin, daemon_tag, ui_installed));
    };

    if fs_ops::is_foreign_launcher(&opt_dir, &bin_dir, "hexu-server") {
        return Err(InstallerError::new(
            "conflict",
            format!(
                "{} already exists and is not managed by hexu",
                fs_ops::link_path(&bin_dir, "hexu-server").display()
            ),
        )
        .hint("move or remove that file and retry"));
    }

    on_event(ProgressEvent::Headline(format!(
        "Downloading {}",
        daemon_target.asset
    )));
    on_event(ProgressEvent::Step {
        component: Component::Daemon,
        status: StepStatus::Active("Fetching checksum".into()),
    });
    let expected = net.fetch_checksum(&daemon_target.repo, &daemon_target.tag, &daemon_target.asset)?;

    let stage = tempfile::Builder::new()
        .prefix(".installer-stage-")
        .tempdir_in(&opt_dir)?;
    let downloaded = stage.path().join(&daemon_target.asset);
    net.download_verified(
        &daemon_target.repo,
        &daemon_target.tag,
        &daemon_target.asset,
        &expected,
        &downloaded,
        cancelled,
        |p| emit_download_progress(Component::Daemon, 0.60, 0.20, p, on_event),
    )?;

    on_event(ProgressEvent::ClearTransfer);
    on_event(ProgressEvent::Step {
        component: Component::Daemon,
        status: StepStatus::Verifying,
    });
    if net::sha256_file(&downloaded)? != expected {
        return Err(InstallerError::new(
            "checksum",
            format!("SHA-256 verification failed for {}", daemon_target.asset),
        ));
    }

    on_event(ProgressEvent::Headline(format!(
        "Installing {}",
        daemon_target.asset
    )));
    on_event(ProgressEvent::Step {
        component: Component::Daemon,
        status: StepStatus::Active("Unpacking".into()),
    });

    let files = stage.path().join("files");
    let mut unpack = Command::new(&downloaded);
    unpack.arg(format!("--unpack={}", files.display()));
    let unpacked = fs_ops::run_command(&mut unpack, 120).is_ok_and(|out| out.status.success())
        && fs_ops::release_bin(&files).is_some();

    let version_label = if unpacked {
        let program = fs_ops::release_bin(&files).unwrap();
        if !probe_version(&program) {
            return Err(InstallerError::new(
                "io",
                format!("{} did not start after unpacking", daemon_target.asset),
            )
            .hint(start_probe_hint(false)));
        }
        let pkg = fs_ops::read_text(files.join("package.json"))
            .and_then(|s| serde_json::from_str::<Json>(&s).ok())
            .unwrap_or_default();
        let v = pkg["version"].as_str().unwrap_or_default();
        if net::safe_tag(v) {
            v.to_owned()
        } else {
            daemon_target
                .tag
                .strip_prefix("hexu-server-v")
                .or_else(|| daemon_target.tag.strip_prefix('v'))
                .unwrap_or(&daemon_target.tag)
                .to_owned()
        }
    } else if daemon_target.asset.starts_with("hexu-server-") && probe_version(&downloaded) {
        // Standalone hexu-server binary that does not use self-unpacking.
        fs_ops::mkdir(&files)?;
        let bin_name = format!("hexu-server{EXE}");
        fs::rename(&downloaded, files.join(&bin_name))?;
        daemon_target
            .tag
            .strip_prefix("hexu-server-v")
            .or_else(|| daemon_target.tag.strip_prefix('v'))
            .unwrap_or(&daemon_target.tag)
            .to_owned()
    } else {
        return Err(InstallerError::new(
            "io",
            format!("{} could not unpack itself", daemon_target.asset),
        ));
    };

    if let Some(app) = desktop {
        app.place(&files)?;
    }

    fs_ops::write_private(&files.join(".hexu-tag"), format!("{}\n", daemon_target.tag))?;
    fs_ops::sync_tree(&files)?;

    let base_name = format!("paseo-{version_label}-porffor-{}", net::host());
    let mut release_name = base_name.clone();
    for idx in 2.. {
        if !opt_dir.join(&release_name).exists() {
            break;
        }
        release_name = format!("{base_name}-{idx}");
    }
    let final_dir = opt_dir.join(&release_name);
    fs::rename(&files, &final_dir)?;

    let daemon_bin = activate_release(
        &opt_dir,
        &bin_dir,
        &config.paseo_home,
        &release_name,
        &daemon_target.tag,
        warnings,
    )?;

    let ui_installed = if let Some(app) = desktop {
        let active_dir = if cfg!(windows) {
            final_dir.clone()
        } else {
            opt_dir.join("current")
        };
        let ui_dest = active_dir.join(app.stored);
        link_ui_launcher(&opt_dir, &bin_dir, &ui_dest, warnings)?;
        Some(ui_dest)
    } else {
        None
    };

    on_event(ProgressEvent::Step {
        component: Component::Daemon,
        status: StepStatus::Done(daemon_target.tag.clone()),
    });
    on_event(ProgressEvent::OverallPercent(0.85));
    Ok((Some(daemon_bin), Some(daemon_target.tag.clone()), ui_installed))
}

fn link_ui_launcher(
    opt_dir: &Path,
    bin_dir: &Path,
    ui_target: &Path,
    warnings: &mut Vec<String>,
) -> Result {
    let link = fs_ops::link_path(bin_dir, "hexu-ui");
    if fs_ops::is_foreign_launcher(opt_dir, bin_dir, "hexu-ui") {
        warnings.push(format!(
            "left existing {} untouched (not managed by hexu)",
            link.display()
        ));
        return Ok(());
    }
    fs_ops::create_launcher(ui_target, &link)
}

fn seed_plugins_and_skills(
    hexu_exe: &Path,
    config: &InstallConfig,
    home: &Path,
    daemon_installed: bool,
    warnings: &mut Vec<String>,
) {
    if daemon_installed && !fs_ops::preserve_existing_paseo(home) {
        let mut cmd = Command::new(hexu_exe);
        cmd.args(["plugins", "sync", "--home"])
            .arg(home)
            .env("HEXU_PREFIX", &config.prefix);
        match fs_ops::run_command(&mut cmd, 30) {
            Ok(out) if out.status.success() => {}
            Ok(out) => {
                let msg = String::from_utf8_lossy(&out.stderr).trim().to_owned();
                if !msg.is_empty() {
                    warnings.push(format!("bundled plugin sync skipped: {msg}"));
                }
            }
            Err(err) => warnings.push(format!("bundled plugin sync skipped: {err}")),
        }
    }

    let mut skills_cmd = Command::new(hexu_exe);
    skills_cmd
        .args(["skills", "install", "--all"])
        .env("HEXU_PREFIX", &config.prefix)
        .env("PASEO_HOME", home);
    match fs_ops::run_command(&mut skills_cmd, 30) {
        Ok(out) if out.status.success() => {}
        Ok(out) => {
            let msg = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            if !msg.is_empty() {
                warnings.push(format!("bundled skill install skipped: {msg}"));
            }
        }
        Err(err) => warnings.push(format!("bundled skill install skipped: {err}")),
    }
}

pub fn run_install(
    config: &InstallConfig,
    cancelled: &AtomicBool,
    on_event: impl FnMut(ProgressEvent),
) -> Result<InstallOutcome> {
    run_install_with_options(config, InstallOptions::default(), cancelled, on_event)
}

pub fn run_install_with_options(
    config: &InstallConfig,
    options: InstallOptions,
    cancelled: &AtomicBool,
    mut on_event: impl FnMut(ProgressEvent),
) -> Result<InstallOutcome> {
    check_cancelled(cancelled)?;
    for component in Component::ALL {
        on_event(ProgressEvent::Step {
            component,
            status: StepStatus::Pending,
        });
    }
    on_event(ProgressEvent::Headline("Checking latest releases".into()));
    on_event(ProgressEvent::OverallPercent(0.02));

    let opt_dir = config.opt_dir();
    let bin_dir = config.bin_dir();
    let lock = PrefixLock::acquire(&config.prefix.join("opt").join(".hexu.lock"), &opt_dir)?;

    let net = Net {
        timeout_secs: config.timeout_secs,
    };
    let DiscoveredReleases { hexu, ui, daemon } = net.discover_releases()?;
    check_cancelled(cancelled)?;

    let (hexu_exe, hexu_tag) = install_cli(net, hexu, &bin_dir, cancelled, &mut on_event)?;

    let mut warnings = Vec::new();
    let ui_stage_dir = tempfile::tempdir_in(&config.prefix)?;
    let desktop = if options.install_ui {
        prepare_desktop(net, ui, &opt_dir, ui_stage_dir.path(), cancelled, &mut on_event)?
    } else {
        on_event(ProgressEvent::Step {
            component: Component::Ui,
            status: StepStatus::Skipped("Not selected".into()),
        });
        on_event(ProgressEvent::OverallPercent(0.60));
        None
    };

    let (daemon_exe, daemon_tag, ui_exe) = if options.install_daemon {
        install_daemon_and_place_ui(
            net,
            daemon.as_ref(),
            desktop.as_ref(),
            config,
            cancelled,
            &mut warnings,
            &mut on_event,
        )?
    } else {
        on_event(ProgressEvent::Step {
            component: Component::Daemon,
            status: StepStatus::Skipped("Not selected".into()),
        });
        let ui_installed = if let Some(app) = desktop.as_ref() {
            let ui_dir = active_release_dir(&opt_dir).unwrap_or_else(|| opt_dir.join("hexu-ui"));
            let path = if app.downloaded {
                app.place(&ui_dir)?
            } else {
                app.executable.clone()
            };
            link_ui_launcher(&opt_dir, &bin_dir, &path, &mut warnings)?;
            Some(path)
        } else {
            None
        };
        on_event(ProgressEvent::OverallPercent(0.85));
        (None, None, ui_installed)
    };
    let ui_tag = desktop.and_then(|app| app.tag);

    check_cancelled(cancelled)?;
    on_event(ProgressEvent::Headline("Finishing setup".into()));
    let skip_integration = config.skip_system_integration || !options.install_integration;
    if options.install_integration {
        on_event(ProgressEvent::Step {
            component: Component::Integration,
            status: StepStatus::Active("Updating PATH and desktop integration".into()),
        });
    } else {
        on_event(ProgressEvent::Step {
            component: Component::Integration,
            status: StepStatus::Skipped("Not selected".into()),
        });
    }
    on_event(ProgressEvent::OverallPercent(0.90));

    let user = fs_ops::user_home();
    let layout = fs_ops::paseo_home::Layout::new(&user);
    if !skip_integration && fs_ops::paseo_home::named(&user).is_none() {
        if let Err(err) = layout.link() {
            warnings.push(format!(
                "could not link {} and {}: {err}",
                layout.home.display(),
                layout.upstream.display()
            ));
        }
    }
    // The link may be new, and hexu uses its own name for the home.
    let home = layout.rebase(&config.paseo_home);

    let user_path = if skip_integration {
        UserPathStatus::Skipped
    } else if cfg!(windows) {
        match win_system::register_user_path(&bin_dir, skip_integration) {
            Ok(true) => UserPathStatus::Added,
            Ok(false) => UserPathStatus::AlreadyPresent,
            Err(err) => {
                warnings.push(format!(
                    "Could not add {} to your PATH. Add it manually or rerun the installer. {}",
                    bin_dir.display(),
                    err.message
                ));
                UserPathStatus::Failed
            }
        }
    } else if cfg!(target_os = "linux") {
        match linux_system::register_user_path(&bin_dir, skip_integration) {
            Ok(true) => UserPathStatus::Added,
            Ok(false) => UserPathStatus::AlreadyPresent,
            Err(err) => {
                warnings.push(format!(
                    "Could not add {} to your PATH. Add it manually or rerun the installer. {}",
                    bin_dir.display(),
                    err.message
                ));
                UserPathStatus::Failed
            }
        }
    } else {
        UserPathStatus::Skipped
    };

    let mut shortcut_path = None;
    let mut url_handlers_registered = false;
    if cfg!(windows) {
        if let Some(ui_path) = &ui_exe {
            match win_system::create_start_menu_shortcut(ui_path, skip_integration) {
                Ok(path) => shortcut_path = path,
                Err(err) => warnings.push(err.message),
            }
            match win_system::register_url_handlers(ui_path, skip_integration) {
                Ok(ok) => url_handlers_registered = ok,
                Err(err) => warnings.push(err.message),
            }
        }
    } else if cfg!(target_os = "linux") && !skip_integration {
        if let Some(ui_path) = &ui_exe {
            let ui_launcher = fs_ops::link_path(&bin_dir, "hexu-ui");
            let desktop_exec = if ui_launcher.exists() {
                ui_launcher.as_path()
            } else {
                ui_path.as_path()
            };
            match linux_system::install_desktop_entry_and_icons(desktop_exec, skip_integration) {
                Ok(path) => shortcut_path = path,
                Err(err) => warnings.push(err.message),
            }
            match linux_system::register_url_handlers(shortcut_path.as_deref(), skip_integration) {
                Ok(ok) => url_handlers_registered = ok,
                Err(err) => warnings.push(err.message),
            }
        }
        if let Some(daemon_path) = &daemon_exe {
            let daemon_launcher = fs_ops::link_path(&bin_dir, "hexu-server");
            let unit_exec = if daemon_launcher.exists() {
                daemon_launcher.as_path()
            } else {
                daemon_path.as_path()
            };
            if let Err(err) =
                linux_system::install_systemd_user_unit(unit_exec, &config.prefix, skip_integration)
            {
                warnings.push(err.message);
            }
        }
    }

    // `hexu plugins sync` takes this lock itself, so release it once our own changes are done.
    drop(lock);
    if options.install_integration {
        seed_plugins_and_skills(&hexu_exe, config, &home, daemon_exe.is_some(), &mut warnings);

        let summary = if warnings.is_empty() {
            "Setup complete"
        } else {
            "Completed with warnings"
        };
        on_event(ProgressEvent::Step {
            component: Component::Integration,
            status: StepStatus::Done(summary.into()),
        });
    }
    on_event(ProgressEvent::Headline("hexu is installed".into()));
    on_event(ProgressEvent::OverallPercent(1.0));

    Ok(InstallOutcome {
        prefix: config.prefix.clone(),
        bin_dir,
        hexu_exe,
        hexu_tag,
        ui_exe,
        ui_tag,
        daemon_exe,
        daemon_tag,
        user_path,
        shortcut_path,
        url_handlers_registered,
        warnings,
    })
}

pub fn launch_ui(ui_exe: &Path, prefix: &Path) -> Result {
    let mut cmd = Command::new(ui_exe);
    cmd.env("HEXU_PREFIX", prefix)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for key in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
        cmd.env_remove(key);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        cmd.creation_flags(DETACHED_PROCESS);
    }
    cmd.spawn()
        .map_err(|err| InstallerError::new("io", format!("could not launch hexu-ui: {err}")))?;
    Ok(())
}

pub fn run_headless(args: &Args) -> i32 {
    if args.show_version {
        println!("hexu-installer {VERSION}");
        return 0;
    }
    if args.show_help {
        print!("{}", help_text());
        return 0;
    }

    let config = InstallConfig::from_args(args);
    let interactive = io::stdin().is_terminal() && !args.yes;
    if !args.yes {
        if !io::stdin().is_terminal() {
            eprintln!("hexu-installer: stdin is not a terminal; pass --yes to install non-interactively");
            return 2;
        }
        println!("hexu installer {VERSION}");
        println!("A blazingly fast home for all your coding agents.\n");
        println!("Install prefix: {}", config.prefix.display());
        println!("Components:");
        for component in Component::ALL {
            println!("  - {}", component.title());
        }
        print!("\nInstall hexu now? [Y/n] ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        if io::stdin().read_line(&mut line).is_err() {
            eprintln!("hexu-installer: could not read response");
            return 1;
        }
        let answer = line.trim().to_ascii_lowercase();
        if !answer.is_empty() && answer != "y" && answer != "yes" {
            println!("Installation cancelled.");
            return 0;
        }
    }

    let cancelled = AtomicBool::new(false);
    let mut last_headline = String::new();
    let result = run_install(&config, &cancelled, |event| match event {
        ProgressEvent::Headline(text) if text != last_headline => {
            println!("==> {text}");
            last_headline = text;
        }
        ProgressEvent::Step { component, status } => match status {
            StepStatus::Done(detail) => println!("  [ok] {}: {detail}", component.title()),
            StepStatus::Skipped(detail) => println!("  [skip] {}: {detail}", component.title()),
            StepStatus::Failed(detail) => eprintln!("  [fail] {}: {detail}", component.title()),
            _ => {}
        },
        _ => {}
    });

    match result {
        Ok(outcome) => {
            println!("\nInstalled hexu {} to {}", outcome.hexu_tag, outcome.prefix.display());
            if let Some(ui_tag) = &outcome.ui_tag {
                println!("  hexu-ui:     {ui_tag}");
            }
            if let Some(daemon_tag) = &outcome.daemon_tag {
                println!("  hexu-server: {daemon_tag}");
            }
            println!("  User PATH:   {}", outcome.user_path.description());
            for warning in &outcome.warnings {
                eprintln!("warning: {warning}");
            }
            if !args.no_launch
                && let Some(ui_exe) = &outcome.ui_exe
            {
                let should_launch = if interactive {
                    print!("\nLaunch hexu now? [Y/n] ");
                    let _ = io::stdout().flush();
                    let mut reply = String::new();
                    let _ = io::stdin().read_line(&mut reply);
                    let r = reply.trim().to_ascii_lowercase();
                    r.is_empty() || r == "y" || r == "yes"
                } else {
                    true
                };
                if should_launch {
                    if let Err(err) = launch_ui(ui_exe, &outcome.prefix) {
                        eprintln!("warning: {err}");
                    }
                }
            }
            0
        }
        Err(err) => {
            eprintln!("hexu-installer: {err}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_flags_and_rejects_invalid_options() {
        let parsed = Args::parse(["--yes", "--no-launch", "--dir", "/tmp/hexu-test"]).unwrap();
        assert!(parsed.yes);
        assert!(parsed.no_launch);
        assert_eq!(parsed.dir, Some(PathBuf::from("/tmp/hexu-test")));
        assert!(parsed.wants_console());

        let eq = Args::parse(["--dir=/tmp/custom", "--headless"]).unwrap();
        assert_eq!(eq.dir, Some(PathBuf::from("/tmp/custom")));
        assert!(eq.headless);

        assert!(Args::parse(["--dir"]).is_err());
        assert!(Args::parse(["--dir", "--no-launch"]).is_err());
        assert_eq!(
            Args::parse(["--dir=--scratch"]).unwrap().dir,
            Some(PathBuf::from("--scratch"))
        );
        assert!(Args::parse(["--dir="]).is_err());
        assert!(Args::parse(["--unknown"]).is_err());
    }

    #[test]
    fn formats_byte_sizes_and_transfer_rates() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(15 * 1024 * 1024), "15.0 MB");
        assert_eq!(
            format_transfer(10 * 1024 * 1024, Some(20 * 1024 * 1024), 5.0 * 1024.0 * 1024.0),
            "10.0 MB / 20.0 MB  (5.0 MB/s)"
        );
    }

    #[test]
    fn gui_copy_and_component_titles_use_hexu_server_not_hexud() {
        assert_eq!(Component::Daemon.title(), "hexu-server background service");
        for component in Component::ALL {
            assert!(
                !component.title().to_ascii_lowercase().contains("hexud"),
                "stale hexud label in component title: {}",
                component.title()
            );
        }

        assert!(
            WELCOME_ITEMS.iter().any(|(name, _)| *name == "hexu-server"),
            "welcome screen must list hexu-server"
        );
        for (name, desc) in WELCOME_ITEMS {
            assert!(
                !name.to_ascii_lowercase().contains("hexud")
                    && !desc.to_ascii_lowercase().contains("hexud"),
                "stale hexud label in welcome item: {name}: {desc}"
            );
        }

        let outcome = InstallOutcome {
            prefix: PathBuf::from(r"C:\Users\Alex\.local"),
            bin_dir: PathBuf::from(r"C:\Users\Alex\.local\bin"),
            hexu_exe: PathBuf::from(r"C:\Users\Alex\.local\bin\hexu.exe"),
            hexu_tag: "hexu-v1.1.7".into(),
            ui_exe: Some(PathBuf::from(r"C:\Users\Alex\.local\opt\hexu\hexu-ui.exe")),
            ui_tag: Some("hexu-ui-v1.2.0".into()),
            daemon_exe: Some(PathBuf::from(r"C:\Users\Alex\.local\opt\hexu\hexu-server.exe")),
            daemon_tag: Some("hexu-server-v0.24.0".into()),
            user_path: UserPathStatus::Added,
            shortcut_path: Some(PathBuf::from(r"C:\Users\Alex\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\hexu.lnk")),
            url_handlers_registered: true,
            warnings: Vec::new(),
        };
        let rows = done_summary_rows(&outcome);
        for (status, expected) in [
            (UserPathStatus::Added, "Added. Open a new terminal to use hexu."),
            (UserPathStatus::AlreadyPresent, "Already configured"),
            (UserPathStatus::Skipped, "Skipped"),
            (UserPathStatus::Failed, "Could not update PATH"),
        ] {
            let outcome = InstallOutcome { user_path: status, ..outcome.clone() };
            assert!(done_summary_rows(&outcome).contains(&("User PATH", expected.into())));
        }
        assert!(
            rows.iter()
                .any(|(k, v)| *k == "hexu-server" && v == "hexu-server-v0.24.0"),
            "done summary must label server as hexu-server: {rows:?}"
        );
        for (k, v) in &rows {
            assert!(
                !k.to_ascii_lowercase().contains("hexud")
                    && !v.to_ascii_lowercase().contains("hexud"),
                "stale hexud label in done summary row: {k}: {v}"
            );
        }

        for (name, source) in [
            ("gui_windows.rs", include_str!("gui_windows.rs")),
            ("gui_linux.rs", include_str!("gui_linux.rs")),
            ("gui_renderer.rs", include_str!("gui_renderer.rs")),
        ] {
            assert!(
                !source.to_ascii_lowercase().contains("hexud"),
                "{name} must not contain stale hexud text"
            );
        }
    }
}
