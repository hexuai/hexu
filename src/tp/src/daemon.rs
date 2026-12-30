use super::*;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;
pub fn pid(reply: &Json) -> Option<u32> {
    reply["pid"]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .filter(|&v| v > 0)
}
pub fn basic(reply: &Json) -> Json {
    let id = pid(reply);
    #[cfg(target_os = "linux")]
    let limits = id.map(linux::limits);
    #[cfg(not(target_os = "linux"))]
    let limits = Json::Null;
    json!({
        "running": id.is_some(),
        "pid": id,
        "listen": id.and_then(|_|reply["listen"].as_str()),
        "limits": limits,
    })
}
fn gib(n: u64) -> String {
    if n == 0 {
        "0".into()
    } else if n >= 1 << 30 {
        format!("{:.1}G", n as f64 / 1073741824.)
    } else {
        format!("{}M", (n as f64 / 1048576.).round())
    }
}
pub fn limits_text(l: &Json) -> String {
    let n = |s: &str| l[s].as_u64();
    let mut parts = vec![];
    let mut lines = vec![];
    if let Some(max) = n("memory_bytes") {
        parts.push(format!(
            "memory {} of {}",
            gib(n("memory_used_bytes").unwrap_or(0)),
            gib(max)
        ))
    } else if let Some(used) = n("memory_used_bytes") {
        parts.push(format!("memory {} (unlimited)", gib(used)))
    }
    if let Some(v) = n("swap_bytes") {
        parts.push(format!("swap {}", gib(v)))
    }
    if let Some(v) = l["cpu_cores"].as_f64() {
        parts.push(format!("{v} cores"))
    }
    if let Some(v) = n("tasks") {
        parts.push(format!("{v} tasks"))
    }
    if let Some(v) = n("workspaces_active").filter(|n| *n > 0) {
        parts.push(format!(
            "{v} workspace{}{}",
            if v == 1 { "" } else { "s" },
            n("workspaces_memory_bytes").map_or(String::new(), |m| format!(" ({})", gib(m)))
        ))
    }
    if let Some(v) = n("process_memory_bytes") {
        lines.push(format!("memory {} for each process", gib(v)))
    }
    if !parts.is_empty() {
        lines.push(format!(
            "{} ({})",
            parts.join(", "),
            l["group"].as_str().unwrap_or("null")
        ))
    }
    if lines.is_empty() {
        "none".into()
    } else {
        lines.join("; ")
    }
}
pub fn text(d: &Json) -> String {
    let Some(id) = pid(d) else {
        return "daemon: not running".into();
    };
    let mut msg = format!(
        "daemon: PID {id}, {}",
        d["listen"]
            .as_str()
            .map_or("not ready".into(), |s| format!("listening on {s}"))
    );
    if d["limits"].is_object() {
        msg += &format!("\nlimits: {}", limits_text(&d["limits"]))
    }
    msg
}
fn sandbox(p: &Paths) -> Result<Vec<String>> {
    let saved = settings::saved()?;
    let cfg = settings::daemon(&p.home);
    if let Some(e) = cfg.issue {
        return Err(error("parse", e));
    }
    let mode = cfg.data["daemon"]["workspaceSandbox"].s("mode");
    let wanted = settings::value(&saved, "sandbox");
    let need = match mode {
        "cgroup" | "systemd" if !cfg!(target_os = "linux") => Some("Linux"),
        "job" if !cfg!(windows) => Some("Windows"),
        "process-group" if cfg!(windows) => Some("Linux or macOS"),
        _ => None,
    };
    if let Some(os) = need {
        return Err(error(
            "unsupported",
            format!("workspace-sandbox={mode} needs {os}"),
        )
        .hint("run: tp config set workspace-sandbox auto"));
    }
    if mode == "cgroup" && wanted == "none" && var("PASEO_WORKSPACE_CGROUP_ROOT").is_none() {
        return Err(error(
            "unsupported",
            "sandbox=none does not delegate a workspace cgroup",
        )
        .hint("set sandbox to auto, systemd, or cgroup"));
    }
    #[cfg(target_os = "linux")]
    {
        linux::sandbox(p, &saved, mode == "cgroup")
    }
    #[cfg(not(target_os = "linux"))]
    {
        for (k, v) in saved.as_object().unwrap() {
            if k.ends_with("-mount") && v != "none" {
                return Err(error("unsupported", format!("{k} needs Linux")));
            }
        }
        if !matches!(wanted, "auto" | "none") {
            return Err(
                error("unsupported", format!("sandbox {wanted} needs Linux"))
                    .hint("run: tp config unset sandbox"),
            );
        }
        if wanted != "none" {
            warn("limits need Linux, so the daemon starts without them")
        }
        Ok(vec![])
    }
}
fn cmd(p: &Paths, bin: &Path, prefix: &[String], args: &[&str]) -> Command {
    let mut cmd = if let Some((exe, rest)) = prefix.split_first() {
        let mut c = Command::new(exe);
        c.args(rest).arg(bin);
        c
    } else {
        Command::new(bin)
    };
    cmd.arg("daemon")
        .args(args)
        .arg("--home")
        .arg(&p.home)
        .arg("--json");
    #[cfg(windows)]
    if args[0] == "start" {
        windows::agent_env(&mut cmd)
    }
    cmd
}
fn invoke(p: &Paths, bin: &Path, prefix: &[String], args: &[&str]) -> Result<Json> {
    let out = cmd(p, bin, prefix, args)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|_| {
            error("daemon", format!("paseo-tp daemon {} failed", args[0]))
                .hint("see: paseo-tp daemon status")
        })?;
    let raw = String::from_utf8_lossy(&out.stdout);
    let text = raw.trim();
    if !out.status.success() {
        let mut msg = format!("paseo-tp daemon {} failed", args[0]);
        if !text.is_empty() {
            msg += &format!(": {text}")
        }
        return Err(error("daemon", msg).hint("see: paseo-tp daemon status"));
    }
    serde_json::from_str(text).map_err(|_| {
        error(
            "daemon",
            format!("paseo-tp daemon {} did not answer with JSON", args[0]),
        )
    })
}
pub fn observe(p: &Paths) -> Result<Json> {
    invoke(p, &p.required()?, &[], &["status"])
}
pub fn ancestor(id: u32) -> bool {
    let mut parent = process::id();
    while parent > 1 {
        if parent == id {
            return true;
        }
        let next = read(format!("/proc/{parent}/status"))
            .and_then(|s| {
                s.lines()
                    .find_map(|l| l.strip_prefix("PPid:")?.trim().parse::<u32>().ok())
            })
            .unwrap_or(0);
        if next == parent {
            break;
        }
        parent = next;
    }
    false
}
pub fn release_of(p: &Paths, exe: &Path) -> Option<String> {
    // Windows process paths may omit the verbatim prefix returned by canonicalize.
    #[cfg(windows)]
    let executable = exe.canonicalize().ok()?;
    #[cfg(windows)]
    let exe = executable.as_path();
    let rest = exe.strip_prefix(p.opt.canonicalize().ok()?).ok()?;
    let mut it = rest.iter();
    let dir = it.next()?.to_str()?;
    it.next()?;
    Some(dir.into())
}

#[cfg(all(test, windows))]
#[test]
fn release_of_accepts_a_normal_windows_process_path() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let paths = Paths {
        prefix: root.into(),
        opt: root.join("opt").join("turbopaseo"),
        bin: root.join("bin"),
        home: root.join("Paseo Home"),
    };
    let release = paths.opt.join("release with spaces");
    fs::create_dir_all(&release).unwrap();
    let daemon = release.join("paseo-daemon.exe");
    let outside = root.join("other-daemon.exe");
    fs::write(&daemon, []).unwrap();
    fs::write(&outside, []).unwrap();
    assert_eq!(
        release_of(&paths, &daemon).as_deref(),
        Some("release with spaces")
    );
    assert_eq!(release_of(&paths, &outside), None);
}
fn stop_keep(c: &Cli, p: &Paths, bin: &Path) -> Result {
    if !cfg!(windows) {
        c.note("saving daemon state and leaving active agents and terminals running");
        let o = cmd(
            p,
            bin,
            &[],
            &[
                "stop",
                "--keep-terminals",
                "--keep-agents",
                "--timeout",
                "120",
            ],
        )
        .output()?;
        if o.status.success() {
            return Ok(());
        }
        let detail = format!(
            "{}\n{}",
            String::from_utf8_lossy(&o.stderr),
            String::from_utf8_lossy(&o.stdout)
        );
        if ![
            "AGENTS_KEEP_UNSUPPORTED",
            "unknown option '--keep-agents'",
            "unknown option --keep-agents",
        ]
        .iter()
        .any(|s| detail.contains(s))
        {
            return Err(error(
                "daemon",
                format!("paseo-tp daemon stop failed: {}", detail.trim()),
            )
            .hint("see: paseo-tp daemon status"));
        }
        warn(
            "running daemon predates agent survival across supervisor restart; keeping terminals only",
        )
    } else {
        c.note("saving daemon state and leaving terminals running")
    }
    invoke(
        p,
        bin,
        &[],
        &["stop", "--keep-terminals", "--timeout", "120"],
    )?;
    Ok(())
}
pub fn change(c: &Cli, p: &Paths, target: &Json, action: &str) -> Result<(Json, bool)> {
    let bin = p.required()?;
    let id = pid(target);
    match action {
        "start" if id.is_some() => Ok((basic(target), false)),
        "stop" => {
            if id.is_some() {
                c.note("stopping the daemon");
                invoke(p, &bin, &[], &["stop"])?;
                #[cfg(target_os = "linux")]
                linux::cleanup()
            }
            Ok((basic(&Json::Null), id.is_some()))
        }
        "reload" => {
            if id.is_none() {
                return Err(
                    error("not_found", "daemon is not running").hint("start it with: tp start")
                );
            }
            c.note("hot-reloading daemon worker without interrupting active agents or terminals");
            let result = invoke(p, &bin, &[], &["restart", "--timeout", "120"])?;
            let after = observe(p)?;
            if pid(&after).is_none() || after.s("listen").is_empty() {
                return Err(error(
                    "daemon",
                    "reloaded daemon worker readiness was not confirmed",
                )
                .hint("check: tp status"));
            }
            let mut d = basic(&after);
            d["previous_worker_pid"] = result
                .get("previousWorkerPid")
                .unwrap_or(&target["workerPid"])
                .clone();
            d["worker_pid"] = result
                .get("workerPid")
                .unwrap_or(&after["workerPid"])
                .clone();
            Ok((d, true))
        }
        _ => {
            if id.is_some_and(ancestor) {
                return Err(error(
                    "conflict",
                    "restarting the daemon would stop this command too",
                )
                .hint("run it outside the agent"));
            }
            let previous = id.and_then(status::executable);
            let prefix = sandbox(p)?;
            if id.is_some() {
                stop_keep(c, p, &bin)?
            }
            let launch = |exe: &Path| -> Result<Json> {
                c.note("starting the daemon");
                let j = invoke(p, exe, &prefix, &["start"])?;
                if action == "restart"
                    && (pid(&j).is_none() || pid(&j) == id || j.s("listen").is_empty())
                {
                    return Err(
                        error("daemon", "replacement daemon readiness was not confirmed")
                            .hint("check: tp status"),
                    );
                }
                if prefix.iter().any(|s| s == "--user")
                    && var("USER")
                        .is_some_and(|u| !Path::new("/var/lib/systemd/linger").join(u).exists())
                {
                    c.note("it stops when you log out; to keep it running: loginctl enable-linger")
                }
                Ok(j)
            };
            let result = launch(&bin).map_err(|e| {
                let Some(old) = previous.filter(|f| f != &bin && f.exists()) else {return e};
                warn("replacement daemon failed to start; restoring the previous daemon binary");
                match launch(&old) {
                    Ok(j) => error("daemon", format!("replacement daemon failed ({}); restored previous daemon PID {}", e.message, j["pid"])).hint("check: tp status and tp logs"),
                    Err(second) => error("daemon", format!("replacement daemon failed ({}) and restoring previous daemon also failed ({})", e.message,second.message)).hint("start manually with: tp start"),
                }
            });
            #[cfg(target_os = "linux")]
            if action == "restart" {
                linux::cleanup()
            }
            Ok((basic(&result?), true))
        }
    }
}
pub fn apply(c: &Cli, p: &Paths, changed: bool) -> Result<bool> {
    let target = observe(p)?;
    let Some(id) = pid(&target) else {
        return Ok(false);
    };
    let exe = status::executable(id);
    let release = exe.as_deref().and_then(|e| release_of(p, e));
    if target.yes("desktopManaged") || exe.is_some() && release.is_none() {
        warn("running daemon belongs to another installation; skipping automatic handover");
        return Ok(false);
    }
    let restart = if release.is_some() {
        release != p.current()
    } else {
        changed
    };
    change(c, p, &target, if restart { "restart" } else { "reload" })?;
    Ok(true)
}
pub fn run(c: &Cli, p: &Paths) -> Result {
    let _lock = p.lock()?;
    p.required()?;
    let cfg = settings::daemon(&p.home);
    let target = observe(p)?;
    let endpoint = target["listen"].as_str().unwrap_or(&cfg.endpoint);
    c.note(format!("target: {} ({endpoint})", p.home.display()));
    if c.command != "start"
        && !c.has("force")
        && (target.yes("desktopManaged")
            || pid(&target)
                .and_then(status::executable)
                .is_some_and(|e| release_of(p, &e).is_none()))
    {
        return Err(error(
            "conflict",
            format!(
                "daemon PID {} for {} belongs to another installation",
                target["pid"],
                p.home.display()
            ),
        )
        .hint(format!(
            "review tp doctor first; use tp {} --force to proceed",
            c.command
        )));
    }
    let (mut d, changed) = change(c, p, &target, &c.command)?;
    let endpoint = d["listen"].as_str().unwrap_or(endpoint).to_owned();
    d["home"] = json!(p.home);
    d["endpoint"] = json!(endpoint);
    d["changed"] = json!(changed);
    let msg = format!(
        "home: {}\nendpoint: {endpoint}\n{}",
        p.home.display(),
        text(&d)
    );
    c.emit(d, msg)
}
