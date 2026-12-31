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
fn take_dquoted(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    if bytes.first() != Some(&b'"') {
        return None;
    }
    let mut i = 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
        } else if bytes[i] == b'"' {
            return Some((&s[..i + 1], &s[i + 1..]));
        } else {
            i += 1;
        }
    }
    None
}
#[cfg(any(target_os = "linux", test))]
fn take_ws(s: &str) -> Option<&str> {
    let rest = s.trim_start_matches([' ', '\t', '\r', '\n']);
    (rest.len() < s.len()).then_some(rest)
}
#[cfg(any(target_os = "linux", test))]
fn take_shell_token(s: &str) -> Option<(&str, &str)> {
    let b = s.as_bytes();
    if b.is_empty() {
        return None;
    }
    if b[0] == b'"' || b[0] == b'\'' {
        let end = s[1..].find(b[0] as char)?;
        return Some((&s[..end + 2], &s[end + 2..]));
    }
    let end = s
        .find(|c: char| matches!(c, ' ' | '\t' | '\r' | '\n'))
        .unwrap_or(s.len());
    (end > 0).then_some((&s[..end], &s[end..]))
}
#[cfg(any(target_os = "linux", test))]
fn is_dash_c(s: &str) -> bool {
    s.strip_prefix('-')
        .and_then(|r| r.strip_suffix('c'))
        .is_some_and(|mid| mid.bytes().all(|b| b.is_ascii_lowercase()))
}
#[cfg(any(target_os = "linux", test))]
fn rewrite_tpui_exec(body: &str, prefix: &str, target: &str) -> Option<String> {
    let (_, r1) = take_dquoted(body)?;
    let r2 = take_ws(r1)?;
    let (flag, r3) = take_dquoted(r2)?;
    if !is_dash_c(&flag[1..flag.len() - 1]) {
        return None;
    }
    let r4 = take_ws(r3)?;
    let (cmd, r5) = take_dquoted(r4)?;
    if !cmd.contains("exec") {
        return None;
    }
    let r6 = take_ws(r5)?;
    let g1_len = body.len() - r6.len();
    let (_, r7) = take_dquoted(r6)?;
    let r8 = take_ws(r7)?;
    if !r8.starts_with("\"daemon\"") {
        return None;
    }
    let val = service::quote(target);
    Some(format!(
        "{prefix}{}\"{}\"{}",
        &body[..g1_len],
        val.trim_matches('"'),
        r7
    ))
}
#[cfg(any(target_os = "linux", test))]
fn rewrite_shell_exec(body: &str, prefix: &str, target: &str) -> Option<String> {
    let (sh, r1) = take_shell_token(body)?;
    if sh.starts_with(['"', '\'']) {
        return None;
    }
    let r2 = take_ws(r1)?;
    let (flag, r3) = take_shell_token(r2)?;
    if !is_dash_c(flag) {
        return None;
    }
    let r4 = take_ws(r3)?;
    let g1_len = body.len() - r4.len();
    let quote = r4.as_bytes().first().copied()?;
    if !matches!(quote, b'"' | b'\'') || r4.len() < 2 || r4.as_bytes()[r4.len() - 1] != quote {
        return None;
    }
    let inner = &r4[1..r4.len() - 1];
    let after_lead = inner.trim_start_matches([' ', '\t', '\r', '\n']);
    let after_exec = after_lead.strip_prefix("exec")?;
    let cmd = take_ws(after_exec)?;
    let g3_len = inner.len() - cmd.len();
    let safe_t = target.strip_prefix("%h").unwrap_or(target);
    if safe_t.is_empty()
        || !safe_t
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'/' | b'-'))
    {
        return None;
    }
    let q = quote as char;
    Some(format!(
        "{prefix}{}{q}{}{}{q}",
        &body[..g1_len],
        &inner[..g3_len],
        rewrite(cmd, target)?
    ))
}
#[cfg(any(target_os = "linux", test))]
fn rewrite(value: &str, target: &str) -> Option<String> {
    let raw = value.trim();
    let body = raw.trim_start_matches(['-', '@', '+', '!']);
    let prefix = &raw[..raw.len() - body.len()];
    if body.contains([';', '|', '&', '\n', '\r', '\u{60}']) || body.contains("$(") {
        return None;
    }
    if let Some(done) = rewrite_tpui_exec(body, prefix, target) {
        return Some(done);
    }
    if let Some(done) = rewrite_shell_exec(body, prefix, target) {
        return Some(done);
    }
    let (mut first, mut rest) = take_shell_token(body)?;
    if runtime(first.trim_matches(['"', '\''])) {
        rest = rest.trim_start();
        (first, rest) = take_shell_token(rest)?;
    }
    paseo(first.trim_matches(['"', '\'']))
        .then(|| format!("{prefix}{}{rest}", service::quote(target)))
}
#[cfg(any(target_os = "macos", test))]
fn find_plist_tag<'a>(body: &'a str, key_name: &str, open: &str, close: &str) -> Option<(usize, usize)> {
    let mut pos = 0;
    while let Some(k) = body[pos..].find("<key>") {
        let after_k = pos + k + 5;
        let end_k = after_k + body[after_k..].find("</key>")?;
        if body[after_k..end_k].trim() == key_name {
            let after_end = end_k + 6;
            let ws_len = body[after_end..]
                .find(|c: char| !matches!(c, ' ' | '\t' | '\r' | '\n'))?;
            let tag_start = after_end + ws_len;
            if body[tag_start..].starts_with(open) {
                let val_start = tag_start + open.len();
                let val_end = val_start + body[val_start..].find(close)?;
                return Some((val_start, val_end));
            }
        }
        pos = end_k + 6;
    }
    None
}
#[cfg(any(target_os = "macos", test))]
fn launchd(body: &str, target: &str) -> Option<String> {
    let target = service::xml(target);
    let mut text = body.to_owned();
    let mut modified = false;
    if let Some((start, end)) = find_plist_tag(body, "Program", "<string>", "</string>") {
        let val = body[start..end].trim();
        if !paseo(val) && !runtime(val) {
            return None;
        }
        text.replace_range(start..end, &target);
        modified = paseo(val);
    }
    if let Some((arr_start, arr_end)) = find_plist_tag(&text, "ProgramArguments", "<array>", "</array>") {
        let slice = &text[arr_start..arr_end];
        let mut items = Vec::new();
        let mut pos = 0;
        while let Some(s) = slice[pos..].find("<string>") {
            let full_start = pos + s;
            let val_start = full_start + 8;
            let Some(rel_end) = slice[val_start..].find("</string>") else {
                break;
            };
            let val_end = val_start + rel_end;
            let full_end = val_end + 9;
            if !slice[val_start..val_end].contains('<') {
                items.push((full_start, full_end, &slice[val_start..val_end]));
            }
            pos = full_end;
        }
        let first = *items.first()?;
        let last = if runtime(first.2.trim()) {
            *items.get(1)?
        } else {
            first
        };
        if !paseo(last.2.trim()) {
            return None;
        }
        let range = arr_start + first.0..arr_start + last.1;
        text.replace_range(range, &format!("<string>{target}</string>"));
        modified = true;
    }
    modified.then_some(text)
}
#[cfg(target_os = "linux")]
use service::field;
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
        let dirs = service::unit_dirs();
        let root = &dirs[0];
        let mut units = dirs
            .iter()
            .flat_map(list)
            .map(|x| {
                x.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .trim_end_matches(".d")
                    .to_owned()
            })
            .filter(|n| n.to_lowercase().contains("paseo") && n.ends_with(".service"))
            .collect::<std::collections::BTreeSet<_>>();
        if service::unit_path().symlink_metadata().is_ok() {
            units.insert("paseo.service".into());
        }
        let target = service::target(p);
        let mut enabled = 0;
        let systemd = Path::new("/run/systemd/system").exists();
        for name in &units {
            let paths = service::unit_files(&dirs, name);
            let Some(unit) = paths.first() else {
                continue;
            };
            if unit.canonicalize().ok().as_deref() == Some(Path::new("/dev/null")) {
                continue;
            }
            let mut source = unit.clone();
            let mut exec = String::new();
            let mut kill = false;
            let mut reload = None;
            for path in &paths {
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
            let active = service::systemd_state("is-active", name);
            let setting = service::systemd_state("is-enabled", name);
            enabled += usize::from(setting == "enabled");
            let rewritten = rewrite(&exec, &target);
            let stale = rewritten.as_ref().is_some_and(|v| v != &exec)
                || (!exec.contains(&target) && !exec.is_empty());
            let vendor = !source.starts_with(root);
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
                    format!("{active}, {setting}. Current ExecStart={exec}. Expected ExecStart={target} and KillMode=process."),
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
                        if active == "active" && !c.has("include-daemon") {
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
            if service::query(
                "systemctl",
                &["--user", "show", name, "-p", "NeedDaemonReload", "--value"],
            )
            .as_deref()
                == Some("yes")
            {
                self.finding(
                    "service.need_daemon_reload",
                    "warning",
                    unit,
                    "systemd-user",
                    "systemd needs to reload user units",
                    "The configuration changed on disk.",
                    "",
                );
                self.fix(
                    &format!("service.daemon_reload_{suffix}"),
                    "daemon_reload",
                    unit,
                    "Reload systemd user units",
                    false,
                    Fix::Systemd("daemon-reload".into(), name.clone()),
                )
            }
            if active == "failed" {
                self.finding(
                    "service.systemd_unit_failed",
                    "blocker",
                    unit,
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
                    unit,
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
                    unit,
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
                root,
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
                root,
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
        let is_hidden_field = |line: &str| {
            line.split_once('=')
                .is_some_and(|(k, _)| k.trim_matches([' ', '\t']).eq_ignore_ascii_case("hidden"))
        };
        let is_hidden_true = |raw: &str| {
            raw.lines().any(|line| {
                line.trim_end_matches('\r')
                    .split_once('=')
                    .is_some_and(|(k, v)| {
                        k.trim_matches([' ', '\t']).eq_ignore_ascii_case("hidden")
                            && v.trim_matches([' ', '\t']).eq_ignore_ascii_case("true")
                    })
            })
        };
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
                if read(&user).is_some_and(|raw| is_hidden_true(&raw)) {
                    continue;
                }
                self.finding("service.xdg_autostart_system","warning",&path,"xdg-autostart-system",
                    format!("System XDG autostart entry launches Paseo on login: {display}"),
                    "A system-wide Paseo autostart entry can start a competing daemon on login. Override it in ~/.config/autostart with Hidden=true.",
                    &format!("mkdir -p \"{}\" && printf '[Desktop Entry]\\nHidden=true\\n' > \"{}\"",auto.display(),user.display()));
                continue;
            }
            let Some(raw) = read(&path) else { continue };
            if is_hidden_true(&raw) {
                continue;
            }
            let can_fix = !path.is_symlink() && audit::writable(&path);
            let manual = format!("add Hidden=true to \"{display}\"");
            self.finding("service.xdg_autostart_paseo", "warning", &path, "xdg-autostart",
                format!("XDG autostart entry launches Paseo on login: {display}"),
                "An older Paseo or Paseo Bun desktop autostart entry can start a competing daemon on port 6767 on login.",
                if can_fix { "" } else { &manual });
            if can_fix {
                let mut replaced = false;
                let mut updated = String::with_capacity(raw.len() + 16);
                for segment in raw.split_inclusive('\n') {
                    let (body, nl) = segment.strip_suffix('\n').map_or((segment, ""), |b| (b, "\n"));
                    let (body, cr) = body.strip_suffix('\r').map_or((body, ""), |b| (b, "\r"));
                    if !replaced && is_hidden_field(body) {
                        updated.push_str("Hidden=true");
                        updated.push_str(cr);
                        updated.push_str(nl);
                        replaced = true;
                    } else {
                        updated.push_str(segment);
                    }
                }
                if !replaced {
                    if !updated.ends_with('\n') {
                        updated.push('\n');
                    }
                    updated.push_str("Hidden=true\n");
                }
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
