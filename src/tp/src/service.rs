use super::*;
#[cfg(target_os = "linux")]
pub fn unit_path() -> PathBuf {
    config_root().join("systemd/user/paseo.service")
}
pub fn query(program: &str, args: &[&str]) -> Option<String> {
    files::run(Command::new(program).args(args), 2)
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}
pub fn status() -> Json {
    #[cfg(target_os = "linux")]
    {
        if !unit_path().exists()
            && !["/etc", "/usr/lib", "/lib"]
                .iter()
                .any(|r| Path::new(r).join("systemd/user/paseo.service").exists())
        {
            return Json::Null;
        }
        let get = |k: &str| {
            if Path::new("/run/systemd/system").exists() {
                query("systemctl", &["--user", k, "paseo.service"])
                    .and_then(|s| s.lines().next().map(String::from))
                    .filter(|s| s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
            } else {
                None
            }
        };
        json!({
            "manager": "systemd",
            "unit": "paseo.service",
            "enabled": get("is-enabled"),
            "active": get("is-active"),
        })
    }
    #[cfg(target_os = "macos")]
    {
        files::list(home().join("Library/LaunchAgents"))
            .iter()
            .find_map(|p| {
                let n = p.file_name()?.to_str()?;
                (n.to_lowercase().contains("paseo") && n.ends_with(".plist")).then(
                    || json!({"manager":"launchd","unit":n,"enabled":"configured","active":null}),
                )
            })
            .unwrap_or_default()
    }
    #[cfg(windows)]
    {
        if let Some(s) = query("sc.exe", &["query", "paseo"]).filter(|s| s.contains("SERVICE_NAME"))
        {
            return json!({
                "manager": "windows",
                "unit": "paseo",
                "enabled": null,
                "active": if s.contains("RUNNING"){"active"}else{"inactive"},
            });
        }
        if query("schtasks.exe", &["/Query", "/TN", "TurboPaseo"]).is_some() {
            json!({"manager":"schtasks","unit":"TurboPaseo","enabled":"configured","active":null})
        } else {
            Json::Null
        }
    }
}
#[cfg(target_os = "linux")]
pub fn target(p: &Paths) -> String {
    if p.prefix == home().join(".local") {
        "%h/.local/bin/paseo-tp".into()
    } else {
        p.link("paseo-tp").display().to_string()
    }
}
#[cfg(any(target_os = "linux", test))]
pub fn quote(s: &str) -> String {
    let val = if s.starts_with("%h/") {
        s.into()
    } else {
        s.replace('%', "%%").replace('$', "$$")
    };
    let val = val
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r");
    if s.contains(|c: char| c.is_whitespace() || "\"'\\".contains(c)) {
        format!("\"{val}\"")
    } else {
        val
    }
}
#[cfg(target_os = "linux")]
pub fn unit(p: &Paths) -> String {
    let manager = query("systemctl", &["--user", "show-environment"]).unwrap_or_default();
    let mut dirs = vec![p.bin.display().to_string()];
    for dir in manager
        .lines()
        .find_map(|s| s.strip_prefix("PATH="))
        .unwrap_or("")
        .split(':')
        .chain(["/usr/local/bin", "/usr/bin", "/bin"])
    {
        if dir.starts_with('/')
            && !dir.contains(['\r', '\n', '"', '\'', '\\'])
            && !dirs.iter().any(|x| x == dir)
        {
            dirs.push(dir.into())
        }
    }
    dirs.retain(|d| !d.contains([':', '\r', '\n', '"', '\'', '\\']));
    let path = dirs.join(":").replace('%', "%%");
    let exe = quote(&target(p));
    let dir = if p.home == home().join(".paseo") {
        "%h/.paseo".into()
    } else {
        quote(&p.home.display().to_string())
    };
    format!(
        "# Created by tp migrate --install-service\n[Unit]\nDescription=Paseo Daemon\nAfter=network-online.target\nWants=network-online.target\n\n[Service]\nType=simple\nKillMode=process\nEnvironment=\"PATH={path}\"\nExecStart={exe} daemon run --home {dir}\nExecReload={exe} daemon restart --home {dir}\nRestart=on-failure\nRestartSec=3\n\n[Install]\nWantedBy=default.target\n"
    )
}
fn execute(name: &str, args: &[&str]) -> Result {
    let out = files::run(Command::new(name).args(args), 120)?;
    if !out.status.success() {
        return Err(error(
            "daemon",
            format!(
                "{name} {} failed: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            ),
        ));
    }
    Ok(())
}
#[cfg(target_os = "linux")]
pub fn systemctl(action: &str, unit: &str) -> Result {
    if action == "daemon-reload" {
        execute("systemctl", &["--user", action])
    } else {
        execute("systemctl", &["--user", action, unit])
    }
}
#[cfg(target_os = "linux")]
pub fn install_unit(p: &Paths, path: &Path) -> Result {
    let body = unit(p);
    if path.symlink_metadata().is_ok() {
        return Err(error("conflict", "Paseo user service already exists"));
    }
    private(path, &body)?;
    if let Err(failure) =
        systemctl("daemon-reload", "").and_then(|_| systemctl("enable", "paseo.service"))
    {
        if read(path).as_deref() == Some(body.as_str()) {
            fs::remove_file(path)?;
            let _ = systemctl("daemon-reload", "");
        }
        return Err(failure);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn manage(p: &Paths, action: &str) -> Result {
    let path = unit_path();
    let unit_name = "paseo.service";
    match action {
        "install" => {
            p.required()?;
            if !status().is_null() {
                return Err(error("conflict", "Paseo user service already exists"));
            }
            install_unit(p, &path)
        }
        "remove" | "uninstall" => {
            if !read(&path)
                .is_some_and(|s| s.starts_with("# Created by tp migrate --install-service\n"))
            {
                return Err(error("conflict", "service belongs to another installation"));
            }
            systemctl("disable", unit_name)?;
            fs::remove_file(path)?;
            systemctl("daemon-reload", "")
        }
        _ => systemctl(action, unit_name),
    }
}
#[cfg(any(target_os = "macos", test))]
pub fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
#[cfg(target_os = "macos")]
fn manage(p: &Paths, action: &str) -> Result {
    let domain = format!("gui/{}", unsafe { libc::getuid() });
    let label = "sh.paseo.turbopaseo";
    let name = format!("{domain}/{label}");
    let path = home().join(format!("Library/LaunchAgents/{label}.plist"));
    let file = path.to_string_lossy();
    match action {
        "install" => {
            p.required()?;
            if path.exists() {
                return Err(error("conflict", "Paseo LaunchAgent already exists"));
            }
            private(
                &path,
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>Label</key><string>{label}</string><key>ProgramArguments</key><array><string>{}</string><string>daemon</string><string>run</string><string>--home</string><string>{}</string></array><key>RunAtLoad</key><true/><key>KeepAlive</key><true/></dict></plist>
"#,
                    xml(&p.link("paseo-tp").display().to_string()),
                    xml(&p.home.display().to_string())
                ),
            )
        }
        "remove" | "uninstall" => {
            fs::remove_file(path)?;
            Ok(())
        }
        "start" => execute("launchctl", &["bootstrap", &domain, &file]),
        "restart" => execute("launchctl", &["kickstart", "-k", &name]),
        "stop" => execute("launchctl", &["bootout", &name]),
        _ => execute("launchctl", &[action, &name]),
    }
}
#[cfg(windows)]
fn manage(p: &Paths, action: &str) -> Result {
    if status()["manager"] == "windows" {
        return match action {
            "restart" => {
                execute("sc.exe", &["stop", "paseo"])?;
                execute("sc.exe", &["start", "paseo"])
            }
            "enable" | "disable" => execute(
                "sc.exe",
                &[
                    "config",
                    "paseo",
                    "start=",
                    if action == "enable" {
                        "auto"
                    } else {
                        "disabled"
                    },
                ],
            ),
            "start" | "stop" => execute("sc.exe", &[action, "paseo"]),
            _ => Err(error("conflict", "service belongs to another installation")),
        };
    }
    let task = |op: &str| execute("schtasks.exe", &[op, "/TN", "TurboPaseo"]);
    match action {
        "install" => {
            p.required()?;
            if !status().is_null() {
                return Err(error("conflict", "Paseo task already exists"));
            }
            execute(
                "schtasks.exe",
                &[
                    "/Create",
                    "/SC",
                    "ONLOGON",
                    "/TN",
                    "TurboPaseo",
                    "/TR",
                    &format!(
                        "\"{}\" start --home \"{}\"",
                        env::current_exe()?.display(),
                        p.home.display()
                    ),
                ],
            )
        }
        "remove" | "uninstall" => execute("schtasks.exe", &["/Delete", "/TN", "TurboPaseo", "/F"]),
        "enable" | "disable" => execute(
            "schtasks.exe",
            &[
                "/Change",
                "/TN",
                "TurboPaseo",
                if action == "enable" {
                    "/ENABLE"
                } else {
                    "/DISABLE"
                },
            ],
        ),
        "start" => task("/Run"),
        _ => execute(
            &env::current_exe()?.display().to_string(),
            &[action, "--home", &p.home.display().to_string()],
        ),
    }
}
pub fn command(c: &Cli, p: &Paths) -> Result {
    let action = c.words.first().map(String::as_str).unwrap_or("status");
    if c.words.len() > 1
        || !matches!(
            action,
            "status"
                | "enable"
                | "disable"
                | "install"
                | "remove"
                | "uninstall"
                | "start"
                | "stop"
                | "restart"
        )
    {
        return Err(usage(
            "usage: tp service [status|install|enable|disable|start|stop|restart|remove]",
        ));
    }
    if action != "status" {
        let _lock = matches!(action, "install" | "remove" | "uninstall")
            .then(|| p.lock())
            .transpose()?;
        manage(p, action)?
    }
    let j = status();
    let text = if j.is_null() {
        "no configured Paseo service".into()
    } else {
        format!("service: {} ({})", j.s("unit"), j.s("manager"))
    };
    c.emit(json!({"service":j,"changed":action!="status"}), text)
}
