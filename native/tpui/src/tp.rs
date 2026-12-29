//! The `tp` command, and moving this computer from another Paseo to the daemon of TurboPaseo. All of
//! it runs programs, so it belongs on a worker thread.

use crate::{cpu_limit, host, processes};
use serde::Deserialize;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long `tp doctor` or `tp update --check` may take.
const CHECK: Duration = Duration::from_secs(30);
/// How long `tp update` or `tp install` may take to download and unpack a release.
const UPDATE: Duration = Duration::from_secs(10 * 60);
/// How long a daemon may take to stop and start again. `tp` gives the old one two minutes to stop.
const CHANGE: Duration = Duration::from_secs(180);
/// How long the daemon of a service may take until it answers.
const READY: Duration = Duration::from_secs(45);
/// Sorts after the other files that change a service, so that it has the last word.
const OVERRIDE: &str = "zz-turbopaseo.conf";

/// What `tp doctor` says about the installation and the daemon of this computer.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Report {
    pub prefix: String,
    pub tag: Option<String>,
    pub home: String,
    pub endpoint: String,
    pub configured_endpoint: String,
    pub daemon: Option<Daemon>,
    pub executable: Option<String>,
    pub listener: String,
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Daemon {
    pub pid: Option<u32>,
    pub listen: Option<String>,
}

impl Report {
    pub fn pid(&self) -> Option<u32> {
        self.daemon.as_ref()?.pid
    }

    /// Whether the daemon that runs came with TurboPaseo.
    pub fn runs_turbopaseo(&self) -> bool {
        let releases = Path::new(&self.prefix).join("opt").join("turbopaseo");
        let is_in = |folder: &Path| self.executable.as_ref().is_some_and(|file| Path::new(file).starts_with(folder));
        self.pid().is_some() && (is_in(&releases) || releases.canonicalize().is_ok_and(|folder| is_in(&folder)))
    }

    pub fn has_release(&self) -> bool {
        !self.issues.iter().any(|issue| issue == "Paseo is not installed")
    }

    /// Whether the running TurboPaseo daemon is still on an older release than `current`.
    pub fn daemon_needs_restart(&self) -> bool {
        self.runs_turbopaseo()
            && self
                .issues
                .iter()
                .any(|issue| issue.contains("run tp restart to switch releases"))
    }

    fn is_ready(&self) -> bool {
        self.daemon.as_ref().is_some_and(|daemon| daemon.pid.is_some() && daemon.listen.is_some())
    }
}

/// Result of checking GitHub releases against the local `tp` / `paseo-tp` / `tpui` install.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UpdateCheck {
    pub tag: String,
    pub current_tag: Option<String>,
    pub tp_version: Option<String>,
    pub tp_update_available: bool,
    pub paseo_update_available: bool,
    pub tpui_update_available: bool,
    pub update_available: bool,
}

/// Result of running `tp update --json` or `tp install --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UpdateOutcome {
    pub tag: String,
    pub tp_changed: bool,
    pub paseo_changed: bool,
    pub tpui_changed: bool,
    pub changed: bool,
}

/// Older installers used this prefix to keep the existing Paseo command.
const APART: &str = ".local/turbopaseo";

/// Where `tp` is, or its name if it can only be on the PATH. An installation next to another Paseo
/// has to be told its folder, which comes second.
fn program() -> (PathBuf, Option<PathBuf>) {
    let name = if cfg!(windows) { "tp.exe" } else { "tp" };
    let in_folder = |folder: &Path| Some(folder.join("bin").join(name)).filter(|path| path.is_file());
    if let Some(folder) = std::env::var_os("TP_PREFIX").map(PathBuf::from) {
        return (in_folder(&folder).unwrap_or_else(|| name.into()), None);
    }
    let home = std::env::home_dir().unwrap_or_default();
    if let Some(path) = in_folder(&home.join(".local")) {
        return (path, None);
    }
    let apart = home.join(APART);
    in_folder(&apart).map_or_else(|| (name.into(), None), |path| (path, Some(apart)))
}

/// `tp` with `words` as the user types it.
pub fn typed(report: &Report, words: &str) -> String {
    typed_in(Path::new(&report.prefix), &std::env::home_dir().unwrap_or_default(), words)
}

fn typed_in(folder: &Path, home: &Path, words: &str) -> String {
    if cfg!(windows) || folder == home.join(".local") {
        return format!("tp {words}");
    }
    // An installation elsewhere is seldom on the PATH, and has to be told its folder.
    let folder = match folder.strip_prefix(home) {
        Ok(rest) => format!("$HOME/{}", rest.display()),
        Err(_) => folder.display().to_string(),
    };
    format!("TP_PREFIX=\"{folder}\" \"{folder}/bin/tp\" {words}")
}

#[derive(Clone, Debug)]
pub enum Trouble {
    /// `tp` is not installed.
    Missing,
    Failed(String),
}

/// Runs `tp doctor`. Returns its report, and the text of it.
pub fn doctor() -> Result<(Report, String), Trouble> {
    let (program, folder) = program();
    let folder = folder.map(|folder| folder.to_string_lossy().into_owned());
    let envs = folder.as_deref().map(|folder| [("TP_PREFIX", folder)]);
    let mut command = host::command(program, envs.as_ref().map_or(&[], |envs| &envs[..]));
    let text = cpu_limit::run_within(command.args(["doctor", "--json"]), CHECK).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => Trouble::Missing,
        _ => Trouble::Failed(format!("tp doctor failed. {}", crate::state::error_text(&error))),
    })?;
    let report = serde_json::from_str(&text)
        .map_err(|error| Trouble::Failed(format!("Could not read the tp doctor report. {error}")))?;
    Ok((report, text))
}

/// The daemon of this computer and how it was started.
#[derive(Clone, Debug, Default)]
pub struct Local {
    pub report: Report,
    /// The systemd service of this user that runs the daemon.
    pub service: Option<String>,
    /// Whether the service runs TurboPaseo because [`switch`] told it to.
    pub is_switched: bool,
}

pub fn look() -> Result<Local, Trouble> {
    let (report, _) = doctor()?;
    let service = report.pid().and_then(|pid| service_of(Path::new("/proc"), pid));
    let is_switched = service.as_deref().and_then(override_file).is_some_and(|file| file.exists());
    Ok(Local { report, service, is_switched })
}

fn service_of(proc: &Path, pid: u32) -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let (path, _) = cpu_limit::read(proc, pid)?;
    // The service can run a supervisor, of which the daemon is a child.
    let group = cpu_limit::find_group(&path, |main| main == pid || processes::is_daemon(proc, main));
    service_from(&path, group)
}

fn service_from(path: &str, group: std::io::Result<Option<cpu_limit::Group>>) -> Option<String> {
    match group {
        Ok(group) => group?.service().map(str::to_owned),
        // systemd does not answer. The change then fails there, while a daemon that is taken for one
        // without a service would be stopped, and its service with it.
        Err(_) => cpu_limit::service_in(path).map(str::to_owned),
    }
}

/// The file with which `unit` runs TurboPaseo.
fn override_file(unit: &str) -> Option<PathBuf> {
    let set = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|folder| folder.is_absolute());
    let config = set.or_else(|| Some(std::env::home_dir()?.join(".config")))?;
    Some(config.join("systemd").join("user").join(format!("{unit}.d")).join(OVERRIDE))
}

/// Builds a `tp` command targeting the prefix of a known `Report`.
fn command_in_prefix(prefix: &str) -> Command {
    let name = if cfg!(windows) { "tp.exe" } else { "tp" };
    let candidate = Path::new(prefix).join("bin").join(name);
    let program = if candidate.is_file() { candidate } else { PathBuf::from(name) };
    host::command(program, &[("TP_PREFIX", prefix)])
}

/// Checks whether newer releases of `tp`, `paseo-tp`, or `tpui` are available.
/// Falls back to comparing `local.report.tag` against GitHub's latest release tag if the installed
/// `tp` predates `tp update --check`.
pub fn check_updates(local: &Local) -> Result<UpdateCheck, String> {
    let mut command = command_in_prefix(&local.report.prefix);
    command.args(["update", "--check", "--json"]);
    match cpu_limit::run_within(&mut command, CHECK) {
        Ok(text) => parse_update_check(&text),
        Err(error) => {
            let text = crate::state::error_text(&error);
            if text.contains("unknown option --check") || text.contains("takes no --check") {
                let latest = crate::releases::latest_tag(&crate::releases::github_base())?;
                Ok(fallback_update_check(local, &latest))
            } else {
                Err(message_of(&text))
            }
        }
    }
}

fn parse_update_check(text: &str) -> Result<UpdateCheck, String> {
    let line = text
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or(text);
    serde_json::from_str(line)
        .map_err(|error| format!("Could not read tp update --check output: {error}"))
}

fn fallback_update_check(local: &Local, latest: &str) -> UpdateCheck {
    let current = local.report.tag.clone();
    let paseo_update = !local.report.has_release()
        || current.as_deref().is_none_or(|tag| crate::releases::is_newer(latest, tag));
    UpdateCheck {
        tag: latest.to_owned(),
        current_tag: current,
        tp_version: None,
        tp_update_available: paseo_update,
        paseo_update_available: paseo_update,
        tpui_update_available: paseo_update,
        update_available: paseo_update,
    }
}

/// Runs `tp update --json` (or `tp install --json` when `paseo-tp` is not installed yet),
/// forwarding non-empty progress lines from stderr to `on_progress`.
pub fn run_update(
    prefix: &str,
    install_missing: bool,
    only: Option<&str>,
    mut on_progress: impl FnMut(&str),
) -> Result<UpdateOutcome, String> {
    let run_once = |args: &[&str], on_progress: &mut dyn FnMut(&str)| -> Result<String, String> {
        let mut command = command_in_prefix(prefix);
        command.args(args);
        run_streaming(&mut command, UPDATE, on_progress)
    };
    let stdout = if install_missing && only.is_none() {
        run_once(&["install", "--json"], &mut on_progress)?
    } else if let Some(target) = only {
        match run_once(&["update", "--only", target, "--json"], &mut on_progress) {
            Ok(out) => out,
            Err(err) if err.contains("unknown option --only") || err.contains("takes no --only") => {
                // Older `tp` binaries do not know `--only`; run a full update instead.
                run_once(&["update", "--json"], &mut on_progress)?
            }
            Err(err) => return Err(err),
        }
    } else {
        run_once(&["update", "--json"], &mut on_progress)?
    };
    parse_update_outcome(&stdout, install_missing)
}

fn parse_update_outcome(text: &str, from_install: bool) -> Result<UpdateOutcome, String> {
    let line = text
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or(text);
    let mut outcome: UpdateOutcome = serde_json::from_str(line)
        .map_err(|error| format!("Could not read tp update output: {error}"))?;
    if from_install && outcome.changed && !outcome.paseo_changed {
        outcome.paseo_changed = true;
    }
    Ok(outcome)
}

/// Runs `command` with a deadline, streaming stderr lines to `on_progress` and returning stdout.
fn run_streaming(
    command: &mut Command,
    timeout: Duration,
    on_progress: &mut dyn FnMut(&str),
) -> Result<String, String> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("Could not start tp: {error}"))?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let (err_tx, err_rx) = crossbeam_channel::unbounded::<String>();
    let stderr_thread = std::thread::spawn(move || {
        let mut all = String::new();
        if let Some(pipe) = stderr_pipe {
            let reader = BufReader::new(pipe);
            for line in reader.lines().map_while(Result::ok) {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    if !all.is_empty() {
                        all.push('\n');
                    }
                    all.push_str(trimmed);
                    // Skip structured JSON error payloads from progress display.
                    if !trimmed.starts_with('{') {
                        let _ = err_tx.send(trimmed.to_owned());
                    }
                }
            }
        }
        all
    });
    let stdout_thread = std::thread::spawn(move || {
        let mut out = String::new();
        if let Some(mut pipe) = stdout_pipe {
            let _ = pipe.read_to_string(&mut out);
        }
        out
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        while let Ok(line) = err_rx.try_recv() {
            on_progress(&line);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err("tp update timed out".to_owned());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(80)),
            Err(error) => {
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(format!("Could not wait for tp: {error}"));
            }
        }
    };
    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();
    while let Ok(line) = err_rx.try_recv() {
        on_progress(&line);
    }
    if status.success() {
        Ok(stdout)
    } else {
        Err(message_of(if stderr.trim().is_empty() { &stdout } else { &stderr }))
    }
}

/// Restarts the local TurboPaseo daemon to apply an installed update.
/// Call ONLY after explicit user confirmation.
pub fn restart_daemon(local: &Local) -> Result<(), String> {
    if let Some(unit) = &local.service {
        restart_service(unit)?;
        return wait_until_ready(Report::runs_turbopaseo);
    }
    let folder = format!("TP_PREFIX={}", local.report.prefix);
    let tp = Path::new(&local.report.prefix)
        .join("bin")
        .join(if cfg!(windows) { "tp.exe" } else { "tp" });
    let words = ["restart", "--home", local.report.home.as_str(), "--json"];
    let mut command = in_shell(tp.as_os_str(), &folder, &words);
    cpu_limit::run_within(&mut command, CHANGE)
        .map_err(|error| message_of(&crate::state::error_text(&error)))?;
    wait_until_ready(Report::runs_turbopaseo)
}

/// Has the daemon of TurboPaseo take over from the one that runs, or start if none does. Returns once
/// it answers. A service goes back to the daemon it had if that fails.
pub fn switch(local: &Local) -> Result<(), String> {
    let Some(unit) = &local.service else {
        let words: &[&str] = if local.report.pid().is_some() { &["restart", "--force", "--json"] } else { &["start", "--json"] };
        // The folder is that of the report, whatever the user's shell sets.
        let folder = format!("TP_PREFIX={}", local.report.prefix);
        let tp = Path::new(&local.report.prefix).join("bin").join(if cfg!(windows) { "tp.exe" } else { "tp" });
        let mut command = in_shell(tp.as_os_str(), &folder, words);
        cpu_limit::run_within(&mut command, CHANGE).map_err(|error| message_of(&crate::state::error_text(&error)))?;
        return wait_until_ready(Report::runs_turbopaseo);
    };
    let file = override_file(unit).ok_or("There is no folder for the settings of the service")?;
    let paseo = service_cli(Path::new(&local.report.prefix))?;
    let text = service_override(&shell(), &paseo.to_string_lossy(), &local.report.home);
    let folder = file.parent().ok_or("There is no folder for the settings of the service")?;
    std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::write(&file, text))
        .map_err(|error| format!("Could not change {unit}: {error}"))?;
    let changed = restart_service(unit).and_then(|()| wait_until_ready(Report::runs_turbopaseo));
    changed.map_err(|error| match go_back(unit) {
        Ok(()) => format!("{error}. The service runs its earlier daemon again"),
        Err(back) => format!("{error}. Going back failed too: {back}"),
    })
}

/// Has the service `unit` run the daemon that it had before [`switch`]. Returns once it answers.
pub fn go_back(unit: &str) -> Result<(), String> {
    let file = override_file(unit).ok_or("There is no folder for the settings of the service")?;
    match std::fs::remove_file(&file) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("Could not change {unit}: {error}"));
        }
        _ => {}
    }
    restart_service(unit)?;
    wait_until_ready(|_| true)
}

fn restart_service(unit: &str) -> Result<(), String> {
    for words in [&["daemon-reload"][..], &["restart", "--", unit]] {
        let mut command = host::command("systemctl", &[]);
        command.arg("--user").args(words);
        cpu_limit::run_within(&mut command, CHANGE)
            .map_err(|error| format!("systemctl failed: {}", crate::state::error_text(&error)))?;
    }
    Ok(())
}

fn wait_until_ready(is_wanted: impl Fn(&Report) -> bool) -> Result<(), String> {
    let until = Instant::now() + READY;
    loop {
        match doctor() {
            Ok((report, _)) if report.is_ready() && is_wanted(&report) => return Ok(()),
            Err(Trouble::Failed(error)) if Instant::now() >= until => return Err(error),
            _ if Instant::now() >= until => return Err("The daemon did not answer in time".to_owned()),
            _ => std::thread::sleep(Duration::from_millis(500)),
        }
    }
}

/// What `tp` says went wrong. It writes notes, and the error as JSON on the last line.
fn message_of(text: &str) -> String {
    let text = text.rsplit_once(STARTED).map_or(text, |(_, text)| text.trim());
    if text.is_empty() {
        return "tp ended without a message".to_owned();
    }
    let reply: Option<serde_json::Value> = text.lines().last().and_then(|line| serde_json::from_str(line).ok());
    let message = reply.as_ref().and_then(|reply| reply["error"]["message"].as_str());
    message.unwrap_or(text).to_owned()
}

/// The user's shell, if it takes commands like `sh` does.
fn shell() -> String {
    let set = std::env::var("SHELL").unwrap_or_default();
    let name = Path::new(&set).file_name().and_then(OsStr::to_str);
    let is_known = matches!(name, Some("bash" | "zsh" | "ksh" | "dash" | "sh"));
    if is_known { set } else { "/bin/sh".to_owned() }
}

/// Runs the program after it with its arguments in place of the shell.
const EXEC: &str = r#"exec "$0" "$@""#;

/// Goes before the error output of the program. Shells and their startup files write there too.
const STARTED: &str = "shell ready";

/// `program` with the variables of a terminal, and `set` like `NAME=value`. The daemon hands its PATH
/// to the agents, and a window that the desktop started can lack folders of it.
fn in_shell(program: &OsStr, set: &str, words: &[&str]) -> Command {
    if cfg!(windows) {
        let mut command = Command::new(program);
        command.args(words).envs(set.split_once('='));
        return command;
    }
    let mut command = host::command(shell(), &[]);
    let script = format!("echo {STARTED} >&2; {EXEC}");
    command.args(["-ilc", &script, "env", set]).arg(program).args(words);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // An interactive shell takes the terminal that tpui was started from, and waits for it if tpui
        // runs in the background. A new session has none.
        // SAFETY: setsid is async-signal-safe and only changes the new process.
        unsafe { command.pre_exec(|| { libc::setsid(); Ok(()) }) };
    }
    command
}

/// Only switch a service to a launcher managed by tp. A rollback can pair the new name with the old binary.
fn service_cli(prefix: &Path) -> Result<PathBuf, String> {
    let current = prefix.join("opt/turbopaseo/current");
    for name in ["paseo-tp", "paseo"] {
        let link = prefix.join("bin").join(name);
        let Ok(target) = link.read_link() else { continue };
        if (target == current.join(name) || target == current.join("paseo")) && target.is_file() {
            return Ok(link);
        }
    }
    Err("No native CLI launcher found. Run tp install before switching the service.".to_owned())
}

/// Run the selected native launcher from the user's systemd service.
fn service_override(shell: &str, paseo: &str, home: &str) -> String {
    // systemd reads quotes, backslashes, variables and `%` itself.
    let quote = |word: &str| {
        let word = word.replace('\\', r"\\").replace('"', "\\\"").replace('%', "%%").replace('$', "$$");
        format!("\"{word}\"")
    };
    let words = [shell, "-ilc", EXEC, paseo, "daemon", "run", "--home", home].map(quote);
    format!(
        "# Written by the setup wizard of tpui. Without this file the service runs its earlier daemon.\n\
         [Service]\nType=exec\nExecStop=\nExecStart=\nExecStart={}\n",
        words.join(" ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_daemon_belongs_to_turbopaseo_by_its_folder() {
        let report = |executable: &str| Report {
            prefix: "/home/me/.local".into(),
            daemon: Some(Daemon { pid: Some(7), listen: None }),
            executable: Some(executable.into()),
            ..Report::default()
        };
        assert!(report("/home/me/.local/opt/turbopaseo/v1/paseo-daemon").runs_turbopaseo());
        assert!(!report("/usr/bin/node").runs_turbopaseo());
        assert!(!report("/home/me/.local/opt/turbopaseo-old/paseo").runs_turbopaseo());
        let stopped = Report { daemon: Some(Daemon::default()), ..report("/home/me/.local/opt/turbopaseo/v1/paseo") };
        assert!(!stopped.runs_turbopaseo());
    }

    #[test]
    fn a_service_starts_the_daemon_in_the_users_shell() {
        let text = service_override("/bin/zsh", "/opt/my apps/100%/paseo", "/home/me/.paseo");
        let start = text.lines().last().unwrap();
        assert_eq!(
            start,
            r#"ExecStart="/bin/zsh" "-ilc" "exec \"$$0\" \"$$@\"" "/opt/my apps/100%%/paseo" "daemon" "run" "--home" "/home/me/.paseo""#
        );
        // Without an empty one before it, systemd would add the command to the earlier one.
        assert!(text.contains("\nExecStart=\nExecStart="), "{text}");
    }

    #[cfg(unix)]
    #[test]
    fn service_uses_only_the_native_launcher_across_upgrades_and_rollbacks() {
        use std::fs;
        use std::os::unix::fs::symlink;

        let root = std::env::temp_dir().join(format!("tpui-service-cli-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let current = root.join("opt/turbopaseo/current");
        fs::create_dir_all(&current).unwrap();
        fs::create_dir(root.join("bin")).unwrap();
        let old = root.join("bin/paseo");
        let new = root.join("bin/paseo-tp");
        fs::write(current.join("paseo"), "").unwrap();
        fs::write(current.join("paseo-tp"), "").unwrap();
        symlink(current.join("paseo"), &old).unwrap();
        assert_eq!(service_cli(&root).unwrap(), old);
        symlink(current.join("paseo-tp"), &new).unwrap();
        assert_eq!(service_cli(&root).unwrap(), new);
        fs::remove_file(&old).unwrap();
        fs::write(&old, "another installation").unwrap();
        fs::remove_file(&new).unwrap();
        symlink(current.join("paseo"), &new).unwrap();
        assert_eq!(service_cli(&root).unwrap(), new);
        fs::remove_file(&new).unwrap();
        symlink(&old, &new).unwrap();
        assert!(service_cli(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_service_counts_even_if_systemd_does_not_answer() {
        let path = "/user.slice/user-1000.slice/user@1000.service/app.slice/paseo.service";
        let silent = || Err(std::io::ErrorKind::TimedOut.into());
        assert_eq!(service_from(path, silent()).as_deref(), Some("paseo.service"));
        assert_eq!(service_from("/user.slice/user-1000.slice/session-2.scope", silent()), None);
        assert_eq!(service_from(path, Ok(None)), None, "the unit is that of a terminal");
    }

    #[cfg(not(windows))]
    #[test]
    fn a_typed_command_names_an_unusual_folder() {
        let typed = |folder: &str| typed_in(Path::new(folder), Path::new("/home/me"), "stop");
        assert_eq!(typed("/home/me/.local"), "tp stop");
        let apart = r#"TP_PREFIX="$HOME/.local/turbopaseo" "$HOME/.local/turbopaseo/bin/tp" stop"#;
        assert_eq!(typed("/home/me/.local/turbopaseo"), apart);
        assert_eq!(typed("/opt/my tools"), r#"TP_PREFIX="/opt/my tools" "/opt/my tools/bin/tp" stop"#);
    }

    #[test]
    fn an_error_of_tp_is_the_message_in_its_reply() {
        let text = "target: ~/.paseo\n{\"error\":{\"code\":\"conflict\",\"message\":\"the port is in use\"}}";
        assert_eq!(message_of(text), "the port is in use");
        assert_eq!(message_of("no such file"), "no such file");
    }

    #[cfg(unix)]
    #[test]
    fn what_the_shell_writes_is_not_the_error() {
        let words = ["-c", "echo 'the port is in use' >&2; exit 1"];
        let mut command = in_shell(OsStr::new("/bin/sh"), "TP_PREFIX=/tools", &words);
        let error = cpu_limit::run_within(&mut command, CHECK).unwrap_err().to_string();
        assert_eq!(message_of(&error), "the port is in use");
        let mut command = in_shell(OsStr::new("/bin/sh"), "TP_PREFIX=/tools", &["-c", "exit 3"]);
        let error = cpu_limit::run_within(&mut command, CHECK).unwrap_err().to_string();
        assert_eq!(message_of(&error), "tp ended without a message");
        assert_eq!(message_of(&format!("bash: no job control in this shell\n{STARTED}\nno such file")), "no such file");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_in_the_shell_has_no_terminal() {
        let mut command = in_shell(OsStr::new("/bin/sh"), "TP_PREFIX=/tools", &["-c", "cut -d' ' -f6 /proc/$$/stat; echo $$"]);
        let text = cpu_limit::run_within(&mut command, CHECK).unwrap();
        let [.., session, own] = text.lines().collect::<Vec<_>>()[..] else { panic!("{text}") };
        assert_eq!(session, own);
    }

    #[cfg(unix)]
    #[test]
    fn a_program_in_the_shell_gets_its_arguments_as_they_are() {
        let print = "echo \"$TP_PREFIX\" \"$0\" \"$1\"";
        let words = ["-c", print, "two words", "$HOME \"x\""];
        let mut command = in_shell(OsStr::new("/bin/sh"), "TP_PREFIX=/my tools", &words);
        let text = cpu_limit::run_within(&mut command, CHECK).unwrap();
        assert_eq!(text.lines().last(), Some("/my tools two words $HOME \"x\""));
    }

    #[test]
    fn daemon_needs_restart_detects_older_running_release() {
        let mut report = Report {
            prefix: "/home/me/.local".into(),
            daemon: Some(Daemon { pid: Some(42), listen: Some("127.0.0.1:6767".into()) }),
            executable: Some("/home/me/.local/opt/turbopaseo/paseo-1/paseo-daemon".into()),
            issues: vec!["daemon is running paseo-1; run tp restart to switch releases".into()],
            ..Report::default()
        };
        assert!(report.daemon_needs_restart());
        report.issues.clear();
        assert!(!report.daemon_needs_restart());
        report.executable = Some("/usr/bin/node".into());
        report.issues.push("daemon is running paseo-1; run tp restart to switch releases".into());
        assert!(!report.daemon_needs_restart(), "never restart a non-turbopaseo daemon");
    }

    #[test]
    fn update_check_and_outcome_json_parse_cleanly() {
        let check = parse_update_check(
            r#"{"tag":"v0.23.0-tp-9","current_tag":"v0.23.0-tp-8","tp_version":"v0.23.0-tp-8","tp_update_available":true,"paseo_update_available":true,"tpui_update_available":true,"update_available":true}"#,
        )
        .unwrap();
        assert!(check.update_available && check.paseo_update_available && check.tpui_update_available);
        assert_eq!(check.tag, "v0.23.0-tp-9");

        // Older `tp update --json` without `tpui_changed` defaults cleanly.
        let old = parse_update_outcome(
            r#"{"tag":"v0.23.0-tp-9","tp_changed":false,"paseo_changed":true,"changed":true}"#,
            false,
        )
        .unwrap();
        assert!(old.paseo_changed && !old.tpui_changed && old.changed);

        // `tp install --json` maps `changed` to `paseo_changed`.
        let installed = parse_update_outcome(
            r#"{"tag":"v0.23.0-tp-9","path":"/opt/x","changed":true}"#,
            true,
        )
        .unwrap();
        assert!(installed.paseo_changed && installed.changed);

        let local = Local {
            report: Report { tag: Some("v0.23.0-tp-8".into()), ..Report::default() },
            ..Local::default()
        };
        assert!(fallback_update_check(&local, "v0.23.0-tp-9").update_available);
        assert!(!fallback_update_check(&local, "v0.23.0-tp-8").update_available);
    }

    #[cfg(unix)]
    #[test]
    fn run_streaming_forwards_progress_and_extracts_errors() {
        let mut ok_cmd = Command::new("/bin/sh");
        ok_cmd.args([
            "-c",
            "echo 'downloading paseo-tp' >&2; echo 'unpacking paseo-tp' >&2; echo '{\"tag\":\"v9\",\"paseo_changed\":true,\"changed\":true}'",
        ]);
        let mut lines = Vec::new();
        let out = run_streaming(&mut ok_cmd, CHECK, &mut |line| lines.push(line.to_owned())).unwrap();
        assert_eq!(lines, ["downloading paseo-tp", "unpacking paseo-tp"]);
        assert!(parse_update_outcome(&out, false).unwrap().paseo_changed);

        let mut err_cmd = Command::new("/bin/sh");
        err_cmd.args([
            "-c",
            "echo 'downloading paseo-tp' >&2; echo '{\"error\":{\"kind\":\"checksum\",\"message\":\"checksum mismatch\"}}' >&2; exit 6",
        ]);
        let mut err_lines = Vec::new();
        let err = run_streaming(&mut err_cmd, CHECK, &mut |line| err_lines.push(line.to_owned())).unwrap_err();
        assert_eq!(err_lines, ["downloading paseo-tp"]);
        assert_eq!(err, "checksum mismatch");
    }
}
