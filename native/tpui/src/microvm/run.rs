use super::*;
use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

pub(super) const JOB: Duration = Duration::from_secs(30 * 60);
pub(super) const SETUP: Duration = Duration::from_secs(120);

pub(super) fn command(bin: &Path) -> Command {
    let mut cmd = std::process::Command::new(bin);
    crate::host::without_console(&mut cmd);
    cmd.env_clear().stdin(Stdio::null());
    // Only the host-side runtime needs its profile, executable search path and OS services.
    for key in [
        "HOME",
        "USERPROFILE",
        "PATH",
        "SystemRoot",
        "LOCALAPPDATA",
        "APPDATA",
        "XDG_RUNTIME_DIR",
        "TMPDIR",
        "TEMP",
        "TMP",
    ] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    if let Some(home) = std::env::home_dir() {
        cmd.current_dir(home);
    }
    let mut cmd = Command::from(cmd);
    cmd.kill_on_drop(true);
    cmd
}

pub(super) const OUTPUT_LIMIT: usize = 32 * 1024;

// Drain both pipes through EOF even when the guest writes more than we display.
async fn tail(mut pipe: impl AsyncRead + Unpin, limit: usize) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 8192];
    let mut clipped = false;
    loop {
        let n = pipe.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..n]);
        if bytes.len() > limit {
            bytes.drain(..bytes.len() - limit);
            clipped = true;
        }
    }
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if clipped {
        text.insert_str(0, "[Earlier output omitted]\n");
    }
    Ok(text)
}

pub(super) async fn output(cmd: Command, deadline: Duration) -> Result<String, String> {
    output_limit(cmd, deadline, OUTPUT_LIMIT).await
}

pub(super) async fn output_limit(cmd: Command, deadline: Duration, limit: usize) -> Result<String, String> {
    let (status, output) = output_status(cmd, deadline, limit).await?;
    if status.success() { Ok(output) } else { Err(output) }
}

pub(super) async fn output_status(
    mut cmd: Command,
    deadline: Duration,
    limit: usize,
) -> Result<(ExitStatus, String), String> {
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let (status, out, err) = tokio::time::timeout(deadline, async {
        tokio::try_join!(child.wait(), tail(stdout, limit), tail(stderr, OUTPUT_LIMIT))
    })
    .await
    .map_err(|_| "Runtime timed out. Check for a remaining VM.")?
    .map_err(|e| e.to_string())?;
    if !status.success() {
        return Ok((status, format!("Runtime exited with {status}\n{err}{out}")));
    }
    Ok((status, if out.is_empty() { err } else { out }))
}

fn arguments(json: &str) -> Result<Vec<String>, String> {
    let args = serde_json::from_str::<Vec<String>>(json).map_err(|_| "Expected a JSON array of strings.")?;
    if args.iter().any(|arg| arg.contains('\0')) {
        return Err("Arguments cannot contain NUL.".into());
    }
    Ok(args)
}

pub(super) fn harness(settings: &Settings, prompt: String) -> Result<Vec<String>, String> {
    let mut argv = arguments(&settings.harness)?;
    if argv
        .first()
        .is_none_or(|a| a.is_empty() || a.starts_with('-') || a.contains('='))
    {
        return Err("Specify a guest executable and non-interactive arguments.".into());
    }
    if prompt.trim().is_empty() || prompt.contains('\0') || prompt.starts_with('-') {
        return Err("Enter a prompt that does not start with a dash or contain NUL.".into());
    }
    argv.push(prompt);
    Ok(argv)
}

fn mount(path: &str, writable: bool) -> Result<String, String> {
    let rest = if cfg!(windows) && path.as_bytes().get(1) == Some(&b':') {
        &path[2..]
    } else {
        path
    };
    if rest.contains([':', ',']) || path.chars().any(char::is_control) {
        return Err("The workspace path contains a mount separator or control character.".into());
    }
    Ok(format!("{path}{}", if writable { "" } else { ":ro" }))
}

pub(super) fn volume(cfg: &Settings, path: &str) -> Result<String, String> {
    if cfg.image.is_empty() || cfg.image.starts_with('-') || cfg.image.chars().any(char::is_whitespace) {
        return Err("Choose a trusted OCI image.".into());
    }
    mount(path, cfg.writable)?;
    Ok(format!("{path}:/workspace{}", if cfg.writable { "" } else { ":ro" }))
}

pub(super) fn direct(rt: &Runtime, cfg: &Settings, path: &str, argv: &[String], name: &str) -> Result<Command, String> {
    rt.policy(cfg)?;
    let mut cmd = command(&rt.program);
    match rt.backend {
        DockerSandbox => {
            if !argv[0].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') || argv[0] == "shell" {
                return Err("Use a built-in, non-shell sbx agent name.".into());
            }
            if rt
                .program
                .file_stem()
                .is_some_and(|stem| stem.eq_ignore_ascii_case("docker"))
            {
                cmd.arg("sbx");
            }
            cmd.args([
                "--no-input",
                "run",
                "--rm",
                "--name",
                name,
                "--skills",
                "off",
                "--static-mcp",
                "none",
            ]);
            mount(path, true)?;
            if !cfg.writable {
                cmd.arg("--clone");
            }
            cmd.args([&argv[0], path, "--"]).args(&argv[1..]);
        }
        AppleContainer | Libkrun | SmolVm => {
            let volume = volume(cfg, path)?;
            if rt.backend == SmolVm {
                cmd.args(["machine", "run"]);
                smol::configure(&mut cmd, cfg, &volume);
                cmd.arg("--").args(argv);
                return Ok(cmd);
            }
            if rt.backend == Libkrun {
                cmd.arg("--runtime")
                    .arg(rt.resource.as_ref().ok_or("Missing krun runtime.")?);
            }
            cmd.args(["run", "--rm"]);
            if rt.backend == Libkrun {
                cmd.args(["--pull=never", "--http-proxy=false"]);
            }
            if cfg.offline {
                cmd.args(["--network", "none"]);
            }
            cmd.args([
                "--volume",
                &volume,
                "--workdir",
                "/workspace",
                "--entrypoint",
                &argv[0],
                &cfg.image,
            ])
            .args(&argv[1..]);
        }
        Custom => {
            cmd.args(arguments(&cfg.extra_args)?)
                .args([
                    "--workspace",
                    path,
                    "--mount",
                    if cfg.writable { "read-write" } else { "read-only" },
                    "--network",
                    if cfg.offline { "offline" } else { "allow" },
                    "--",
                ])
                .args(argv);
        }
        _ => return Err("This backend needs a dedicated launcher.".into()),
    }
    Ok(cmd)
}

pub(super) fn tart_run(bin: &Path, name: &str, path: &str, writable: bool) -> Result<Command, String> {
    let mut cmd = command(bin);
    cmd.args([
        "run",
        "--no-graphics",
        "--no-clipboard",
        &format!("--dir=workspace:{}", mount(path, writable)?),
        name,
    ]);
    Ok(cmd)
}

async fn tart(bin: &Path, name: &str, cfg: &Settings, folder: &str, argv: &[String]) -> Result<String, String> {
    let mut boot = tart_run(bin, name, folder, cfg.writable)?;
    let mut clone = command(bin);
    clone.args(["clone", "tp-agent", name]);
    output(clone, SETUP).await?;
    let result = async {
        let mut vm = boot
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let root = "/Volumes/My Shared Files/workspace";
        let deadline = tokio::time::Instant::now() + SETUP;
        loop {
            if let Some(status) = vm.try_wait().map_err(|e| e.to_string())? {
                return Err(format!(
                    "Tart stopped during boot ({status}). Check the tp-agent image."
                ));
            }
            let mut ready = command(bin);
            ready.args(["exec", name, "/bin/test", "-d", root]);
            if output(ready, Duration::from_secs(4)).await.is_ok() {
                break;
            }
            if tokio::time::Instant::now() >= deadline {
                return Err("Check the Tart Guest Agent and the workspace automount.".into());
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        let mut exec = command(bin);
        exec.args(["exec", name, "/usr/bin/env", "-C", root]).args(argv);
        let result = output(exec, JOB).await;
        let mut stop = command(bin);
        stop.args(["stop", name]);
        let _ = output(stop, Duration::from_secs(15)).await;
        let _ = vm.kill().await;
        result
    }
    .await;
    let mut delete = command(bin);
    delete.args(["delete", name]);
    if let Err(error) = output(delete, SETUP).await {
        return Err(format!(
            "{}\nCheck disposable clone {name}. {error}",
            result.unwrap_or_else(|e| e)
        ));
    }
    result
}

pub(super) fn workspace(folder: &str) -> Result<PathBuf, String> {
    let path = Path::new(folder);
    if !path.is_absolute() || !path.is_dir() {
        return Err("Select an existing local workspace.".into());
    }
    let canonical = path.canonicalize().map_err(|e| e.to_string())?;
    if canonical.parent().is_none()
        || std::env::home_dir()
            .and_then(|h| h.canonicalize().ok())
            .is_some_and(|home| home.starts_with(&canonical))
    {
        return Err("Choose a project folder. Sharing your home directory or a filesystem root is disabled.".into());
    }
    Ok(canonical)
}

pub(super) async fn launch(rt: Runtime, cfg: Settings, folder: String, prompt: String) -> Result<String, String> {
    rt.policy(&cfg)?;
    let argv = harness(&cfg, prompt)?;
    let canonical = workspace(&folder)?;
    #[cfg(unix)]
    let folder = canonical
        .to_str()
        .ok_or("The workspace path must be UTF-8.")?
        .to_owned();
    let name = format!("tp-{}", crate::browser::new_uuid_v4());
    match rt.backend {
        Firecracker => super::firecracker::run(&rt, &cfg, &canonical, &name, &argv).await,
        Tart => tart(&rt.program, &name, &cfg, &folder, &argv).await,
        _ => output(direct(&rt, &cfg, &folder, &argv, &name)?, JOB).await,
    }
}
