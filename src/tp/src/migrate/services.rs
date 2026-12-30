use super::*;
#[cfg(any(unix, test))]
fn paseo(s: &str) -> bool {
    let name = s.rsplit('/').next().unwrap_or("");
    matches!(
        name,
        "paseo" | "paseo-tp" | "paseo-bun" | "paseo.js" | "paseo.mjs"
    ) || s.contains("@getpaseo/cli")
}
#[cfg(any(unix, test))]
fn runtime(s: &str) -> bool {
    matches!(
        s.rsplit('/').next(),
        Some("node" | "nodejs" | "bun" | "tsx")
    )
}
#[cfg(any(target_os = "linux", test))]
fn rewrite(value: &str, target: &str) -> Option<String> {
    let raw = value.trim();
    let body = raw.trim_start_matches(['-', '@', '+', '!']);
    let prefix = &raw[..raw.len() - body.len()];
    if body.contains([';', '|', '&', '\n', '\r', '\u{60}']) || body.contains("$(") {
        return None;
    }
    let tpui=Regex::new(r#"^("(?:[^"\\]|\\.)*"\s+"-[a-z]*c"\s+"(?:[^"\\]|\\.)*exec(?:[^"\\]|\\.)*"\s+)"(?:[^"\\]|\\.)*"(\s+"daemon".*)$"#).unwrap();
    if let Some(group) = tpui.captures(body) {
        let val = service::quote(target);
        return Some(format!(
            "{prefix}{}\"{}\"{}",
            &group[1],
            val.trim_matches('"'),
            &group[2]
        ));
    }
    let shell = Regex::new(r#"^(\S+\s+-[a-z]*c\s+)(["'])(\s*exec\s+)(.*)(["'])$"#).unwrap();
    if let Some(group) = shell.captures(body) {
        if group[2] != group[5]
            || !Regex::new(r"^(?:%h)?[a-zA-Z0-9_.+/-]+$")
                .unwrap()
                .is_match(target)
        {
            return None;
        }
        return Some(format!(
            "{prefix}{}{}{}{}{}",
            &group[1],
            &group[2],
            &group[3],
            rewrite(&group[4], target)?,
            &group[5]
        ));
    }
    let token = Regex::new(r#"^(?:"[^"]*"|'[^']*'|\S+)"#).unwrap();
    let mut first = token.find(body)?.as_str();
    let mut rest = &body[first.len()..];
    if runtime(first.trim_matches(['"', '\''])) {
        rest = rest.trim_start();
        first = token.find(rest)?.as_str();
        rest = &rest[first.len()..]
    }
    paseo(first.trim_matches(['"', '\'']))
        .then(|| format!("{prefix}{}{rest}", service::quote(target)))
}
#[cfg(any(target_os = "macos", test))]
fn launchd(body: &str, target: &str) -> Option<String> {
    let target = service::xml(target);
    let prog = Regex::new(r"<key>\s*Program\s*</key>\s*<string>([^<]+)</string>").unwrap();
    let mut text = body.to_owned();
    let mut modified = false;
    if let Some(c) = prog.captures(body) {
        if !paseo(c[1].trim()) && !runtime(c[1].trim()) {
            return None;
        }
        text.replace_range(c.get(1)?.range(), &target);
        modified = paseo(c[1].trim());
    }
    let args = Regex::new(r"(?s)<key>\s*ProgramArguments\s*</key>\s*<array>(.*?)</array>").unwrap();
    if let Some(c) = args.captures(&text) {
        let items = Regex::new(r"<string>([^<]+)</string>").unwrap();
        let mut values = items.captures_iter(&c[1]);
        let first = values.next()?;
        let last = if runtime(first[1].trim()) {
            values.next()?
        } else {
            first
        };
        if !paseo(last[1].trim()) {
            return None;
        }
        let offset = c.get(1)?.start();
        let start = c[1].find("<string>")?;
        let range = offset + start..offset + last.get(0)?.end();
        text.replace_range(range, &format!("<string>{target}</string>"));
        modified = true;
    }
    modified.then_some(text)
}
#[cfg(target_os = "linux")]
fn field<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let (k, v) = line.split_once('=')?;
    (k.trim() == name).then(|| v.trim())
}
#[cfg(target_os = "linux")]
fn systemd_content(body: &str, target: &str, kill: bool) -> String {
    let mut result = String::new();
    for line in body.lines() {
        if kill && field(line, "KillMode").is_some() {
            continue;
        }
        if let Some(v) = field(line, "ExecStart").and_then(|s| rewrite(s, target)) {
            result += &format!("ExecStart={v}\n")
        } else if let Some(v) = field(line, "ExecReload")
            .filter(|v| v.contains("daemon restart"))
            .and_then(|s| rewrite(s, target))
        {
            result += &format!("ExecReload={v}\n")
        } else {
            result += line;
            result.push('\n')
        }
        if kill && line.trim() == "[Service]" {
            result += "KillMode=process\n"
        }
    }
    result
}
#[cfg(target_os = "linux")]
pub(super) fn running_unit(p: &Paths, name: &str) -> bool {
    let Some(id) = ws::lock(&p.home).and_then(|j| daemon::pid(&j)) else {
        return false;
    };
    !daemon::ancestor(id)
        && read(format!("/proc/{id}/cgroup")).is_some_and(|s| {
            s.lines()
                .any(|line| line.split('/').any(|part| part == name))
        })
}
impl Plan {
    #[cfg(target_os = "linux")]
    pub(super) fn services(&mut self, c: &Cli, p: &Paths) {
        let root = config_root().join("systemd/user");
        let dirs = [
            root.clone(),
            "/etc/systemd/user".into(),
            "/usr/lib/systemd/user".into(),
            "/lib/systemd/user".into(),
        ];
        let units = dirs
            .iter()
            .flat_map(list)
            .map(|x| {
                x.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .trim_end_matches(".d")
                    .to_string()
            })
            .filter(|n| n.to_lowercase().contains("paseo") && n.ends_with(".service"))
            .collect::<std::collections::BTreeSet<_>>();
        let target = service::target(p);
        let mut enabled = 0;
        let systemd = Path::new("/run/systemd/system").exists();
        for name in &units {
            let Some(unit) = dirs
                .iter()
                .map(|d| d.join(name))
                .find(|path| path.symlink_metadata().is_ok())
            else {
                continue;
            };
            if unit.canonicalize().ok().as_deref() == Some(Path::new("/dev/null")) {
                continue;
            }
            let mut dropins = std::collections::BTreeMap::new();
            for d in dirs.iter().rev() {
                for path in list(d.join(format!("{name}.d"))) {
                    if path.extension().is_some_and(|v| v == "conf") {
                        dropins.insert(path.file_name().unwrap().to_owned(), path);
                    }
                }
            }
            let mut source = unit.clone();
            let mut exec = String::new();
            let mut kill = false;
            let mut reload = None;
            for path in std::iter::once(&unit).chain(dropins.values()) {
                for line in read(path).unwrap_or_default().lines() {
                    if let Some(v) = field(line, "ExecStart") {
                        source = path.to_owned();
                        exec = v.into()
                    }
                    if let Some(v) = field(line, "ExecReload") {
                        reload = rewrite(v, &target)
                    }
                    if let Some(v) = field(line, "KillMode") {
                        kill = v == "process"
                    }
                    if let Some(mount) = field(line, "AssertPathIsMountPoint") {
                        let mounted = mount
                            .trim_start_matches(['!', '-'])
                            .replace("%h", &home().display().to_string());
                        let path = Path::new(&mounted);
                        if !mounted.is_empty()
                            && !read("/proc/mounts").is_some_and(|s| {
                                s.lines()
                                    .any(|l| l.split_whitespace().nth(1) == Some(&mounted))
                            })
                        {
                            self.finding(
                                if path.exists() {
                                    "service.systemd_mount_not_mounted"
                                } else {
                                    "service.systemd_mount_missing"
                                },
                                "warning",
                                path,
                                "systemd",
                                format!("{name} requires {mounted}"),
                                "Check AssertPathIsMountPoint.",
                                "",
                            )
                        }
                    }
                }
            }
            let state = |cmd: &str| {
                systemd
                    .then(|| service::query("systemctl", &["--user", cmd, name]))
                    .flatten()
                    .unwrap_or_default()
            };
            let active = state("is-active");
            let setting = state("is-enabled");
            enabled += usize::from(setting == "enabled");
            let rewritten = rewrite(&exec, &target);
            let stale = rewritten.as_ref().is_some_and(|v| v != &exec)
                || (!exec.contains(&target) && !exec.is_empty());
            let vendor = !source.starts_with(&root);
            let dest = if vendor {
                root.join(format!("{name}.d/zz-turbopaseo.conf"))
            } else {
                source.clone()
            };
            let suffix = key(name);
            if stale || !kill {
                let (id, action) = if !stale {
                    ("systemd_kill_mode", "killmode_systemd")
                } else if vendor {
                    ("stale_systemd_vendor_user", "override_vendor_systemd")
                } else {
                    ("stale_systemd_user", "update_systemd")
                };
                self.finding(
                    &format!("service.{id}"),
                    "warning",
                    &source,
                    "systemd-user",
                    format!("{name} needs migration"),
                    format!("Expected ExecStart={target} and KillMode=process."),
                    "",
                );
                if (!stale || rewritten.is_some() && p.binary().is_some())
                    && !dest.is_symlink()
                    && !dest.parent().unwrap().is_symlink()
                {
                    let orig = read(&dest).unwrap_or_default();
                    let content = if vendor {
                        let mut s = String::from(
                            "# Written by tp migrate. Remove this file to revert to the vendor unit.\n[Service]\nKillMode=process\n",
                        );
                        if stale {
                            if let Some(v) = rewritten {
                                s += &format!("ExecStart=\nExecStart={v}\n")
                            }
                            if let Some(v) = reload {
                                s += &format!("ExecReload=\nExecReload={v}\n")
                            }
                        }
                        s
                    } else {
                        systemd_content(&orig, &target, !kill)
                    };
                    if content != orig {
                        self.fix(
                            &format!("service.{action}_{suffix}"),
                            action,
                            &dest,
                            format!("Update {}", dest.display()),
                            dest.exists(),
                            Fix::Write(content),
                        );
                        if !c.has("include-daemon") {
                            self.manual(&format!("systemctl --user restart {name}"));
                        } else if active == "active" && running_unit(p, name) {
                            self.finding(
                                "service.restart_needed",
                                "warning",
                                &dest,
                                "systemd-user",
                                format!(
                                    "systemd user service {name} needs restart after {}",
                                    if vendor {
                                        "drop-in override"
                                    } else {
                                        "ExecStart update"
                                    }
                                ),
                                format!(
                                    "Restarting {name} interrupts running agents and active turns."
                                ),
                                "",
                            );
                            self.fix(
                                &format!("service.restart_systemd_{suffix}"),
                                "restart_systemd_user",
                                &dest,
                                format!(
                                    "Restart systemd user service {name} (interrupts active agents)"
                                ),
                                false,
                                Fix::Systemd("restart".into(), name.clone()),
                            )
                        }
                    }
                }
            }
            if systemd
                && service::query(
                    "systemctl",
                    &["--user", "show", name, "-p", "NeedDaemonReload", "--value"],
                )
                .as_deref()
                    == Some("yes")
            {
                self.finding(
                    "service.need_daemon_reload",
                    "warning",
                    &unit,
                    "systemd-user",
                    "systemd needs to reload user units",
                    "The configuration changed on disk.",
                    "",
                );
                self.fix(
                    &format!("service.daemon_reload_{suffix}"),
                    "daemon_reload",
                    &unit,
                    "Reload systemd user units",
                    false,
                    Fix::Systemd("daemon-reload".into(), name.clone()),
                )
            }
            if active == "failed" {
                self.finding(
                    "service.systemd_unit_failed",
                    "blocker",
                    &unit,
                    "systemd-user",
                    format!("{name} failed"),
                    "Check the service log.",
                    &format!("journalctl --user -u {name}"),
                )
            }
            if setting == "disabled" {
                self.finding(
                    "service.systemd_unit_disabled",
                    "warning",
                    &unit,
                    "systemd-user",
                    format!("{name} is disabled"),
                    "The daemon will not start automatically.",
                    &format!("systemctl --user enable {name}"),
                )
            }
            if settings::path().exists() {
                self.finding(
                    "service.systemd_vs_tp_config",
                    "info",
                    &unit,
                    "systemd-user",
                    "Check service resource limits",
                    "tp launch limits do not apply to a systemd-managed daemon.",
                    "tp config list",
                )
            }
        }
        if enabled > 1 {
            self.finding(
                "service.conflicting_systemd_units",
                "blocker",
                &root,
                "systemd-user",
                "Multiple user services enabled",
                "Choose a single Paseo service.",
                "",
            )
        }
        if enabled > 0
            && service::query("loginctl", &["show-user", "-p", "Linger", "--value"]).as_deref()
                == Some("no")
        {
            self.finding(
                "service.systemd_linger_disabled",
                "info",
                &root,
                "systemd-user",
                "Linger disabled",
                "The daemon may stop at logout.",
                "loginctl enable-linger",
            )
        }
        if units.is_empty() && systemd {
            let path = service::unit_path();
            self.finding(
                "service.no_systemd_user_unit",
                "info",
                &path,
                "systemd-user",
                "No Paseo systemd user service (paseo.service) is installed",
                "Use --install-service to install a user unit.",
                "",
            );
            if c.has("install-service") && p.binary().is_some() && !path.exists() {
                self.fix(
                    "service.install_systemd_user",
                    "install_systemd_user",
                    &path,
                    "Create and enable paseo.service",
                    false,
                    Fix::Install,
                );
                if c.has("include-daemon") {
                    self.finding(
                        "service.start_new_systemd_user",
                        "info",
                        &path,
                        "systemd-user",
                        "Start newly installed paseo.service user unit",
                        "Starts the service.",
                        "",
                    );
                    self.fix(
                        "service.start_new_systemd_user",
                        "start_systemd_user",
                        &path,
                        "Start paseo.service",
                        false,
                        Fix::Systemd("start".into(), "paseo.service".into()),
                    )
                }
            }
        }
        let auto = config_root().join("autostart");
        let hidden = Regex::new(r"(?im)^[ \t]*Hidden\s*=\s*true\s*$").unwrap();
        let field = Regex::new(r"(?im)^[ \t]*Hidden\s*=.*$").unwrap();
        for path in list(&auto).into_iter().chain(list("/etc/xdg/autostart")) {
            let n = path.file_name().unwrap().to_string_lossy();
            let lower = n.to_lowercase();
            if !lower.ends_with(".desktop")
                || !lower.contains("paseo")
                || lower.contains("tpui")
                || lower.contains("turbopaseo")
            {
                continue;
            }
            let display = path.display();
            if !path.starts_with(&auto) {
                let user = auto.join(n.as_ref());
                if read(&user).is_some_and(|raw| hidden.is_match(&raw)) {
                    continue;
                }
                self.finding("service.xdg_autostart_system","warning",&path,"xdg-autostart-system",
                    format!("System XDG autostart entry launches Paseo on login: {display}"),
                    "A system-wide Paseo autostart entry can start a competing daemon on login. Override it in ~/.config/autostart with Hidden=true.",
                    &format!("mkdir -p \"{}\" && printf '[Desktop Entry]\\nHidden=true\\n' > \"{}\"",auto.display(),user.display()));
                continue;
            }
            let Some(raw) = read(&path) else { continue };
            if hidden.is_match(&raw) {
                continue;
            }
            let can_fix = !path.is_symlink() && audit::writable(&path);
            let manual = format!("add Hidden=true to \"{display}\"");
            self.finding("service.xdg_autostart_paseo", "warning", &path, "xdg-autostart",
                format!("XDG autostart entry launches Paseo on login: {display}"),
                "An older Paseo or Paseo Bun desktop autostart entry can start a competing daemon on port 6767 on login.",
                if can_fix { "" } else { &manual });
            if can_fix {
                let updated = if field.is_match(&raw) {
                    field.replace(&raw, "Hidden=true").into_owned()
                } else {
                    format!(
                        "{raw}{}Hidden=true\n",
                        if raw.ends_with('\n') { "" } else { "\n" }
                    )
                };
                self.fix(
                    &format!("service.disable_autostart_{}", key(&n)),
                    "disable_xdg_autostart",
                    &path,
                    format!(
                        "Back up {display} to {} and disable it with Hidden=true",
                        backup_path(&path).display()
                    ),
                    true,
                    Fix::Write(updated),
                )
            }
        }
        for dir in ["/etc/systemd/system", "/usr/lib/systemd/system"] {
            for path in list(dir) {
                let n = path.file_name().unwrap().to_string_lossy();
                if n.ends_with(".service") && n.contains("paseo") {
                    self.finding(
                        "service.systemd_system_unit",
                        "warning",
                        &path,
                        "systemd-system",
                        "System Paseo service installed",
                        "Review the system unit manually.",
                        "",
                    )
                }
            }
        }
        if service::query("crontab", &["-l"]).is_some_and(|s| {
            s.lines()
                .any(|l| !l.starts_with('#') && l.contains("paseo"))
        }) {
            self.finding(
                "service.crontab_old_paseo",
                "warning",
                Path::new(""),
                "crontab",
                "Paseo in user crontab",
                "Review scheduled commands.",
                "crontab -e",
            )
        }
    }
    #[cfg(target_os = "macos")]
    pub(super) fn services(&mut self, _c: &Cli, p: &Paths) {
        let user = home().join("Library/LaunchAgents");
        for dir in [
            user.clone(),
            "/Library/LaunchAgents".into(),
            "/Library/LaunchDaemons".into(),
        ] {
            for path in list(&dir) {
                let name = path.file_name().unwrap().to_string_lossy();
                if !name.ends_with(".plist") || !name.to_lowercase().contains("paseo") {
                    continue;
                }
                if dir != user {
                    self.finding(
                        "service.launchd_system_plist",
                        "warning",
                        &path,
                        "launchd-system",
                        "System launchd plist found",
                        "Review system jobs manually.",
                        "",
                    );
                    continue;
                }
                let raw = read(&path).unwrap_or_default();
                if let Some(new) =
                    launchd(&raw, &p.link("paseo-tp").display().to_string()).filter(|s| s != &raw)
                {
                    self.finding(
                        "service.stale_launchd_agent",
                        "warning",
                        &path,
                        "launchd-user",
                        "LaunchAgent points at another installation",
                        "Reload after migration.",
                        "",
                    );
                    if p.binary().is_some() && !path.is_symlink() {
                        self.fix(
                            &format!("service.update_launchd_{}", key(&name)),
                            "update_launchd_agent",
                            &path,
                            format!("Update {name}"),
                            true,
                            Fix::Write(new),
                        )
                    }
                }
            }
        }
    }
    #[cfg(windows)]
    pub(super) fn services(&mut self, _c: &Cli, _p: &Paths) {
        if let Some(base) = var("APPDATA") {
            for path in list(Path::new(&base).join("Microsoft/Windows/Start Menu/Programs/Startup"))
            {
                if path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_lowercase()
                    .contains("paseo")
                {
                    self.finding(
                        "service.windows_startup",
                        "warning",
                        &path,
                        "Startup",
                        "Paseo startup shortcut",
                        "Review startup programs.",
                        "",
                    )
                }
            }
        }
        if service::query("schtasks.exe", &["/Query", "/FO", "CSV", "/V"])
            .is_some_and(|s| s.to_lowercase().contains("paseo"))
        {
            self.finding(
                "service.windows_scheduled_task",
                "warning",
                Path::new(""),
                "schtasks",
                "Paseo scheduled task",
                "Review Task Scheduler.",
                "",
            )
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands() {
        for old in [
            "paseo",
            "/bin/paseo-bun",
            "node /opt/@getpaseo/cli/index.js",
        ] {
            assert_eq!(
                rewrite(&format!("{old} daemon run"), "%h/bin/paseo-tp").unwrap(),
                "%h/bin/paseo-tp daemon run"
            )
        }
        assert!(rewrite("/bin/sh -c 'exec paseo && x'", "/tp").is_none());
        assert_eq!(
            rewrite("/bin/zsh -ilc \"exec paseo daemon run\"", "/tp").unwrap(),
            "/bin/zsh -ilc \"exec /tp daemon run\""
        );
    }
    #[test]
    fn launch_agent() {
        let b = "<key>ProgramArguments</key><array><string>node</string><string>paseo.js</string><string>daemon</string></array>";
        assert_eq!(
            launchd(b, "/A&B/paseo-tp").unwrap(),
            "<key>ProgramArguments</key><array><string>/A&amp;B/paseo-tp</string><string>daemon</string></array>"
        );
        assert!(launchd("<dict/>", "/tp").is_none());
    }
}
