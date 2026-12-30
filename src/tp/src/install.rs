use super::*;
use files::{list, tag};

#[cfg(any(windows, target_os = "linux"))]
#[path = "../../../native/tpui/install/url_handlers.rs"]
mod url_handlers;
pub const UI_MARK: &str = "X-Turbopaseo-Managed=true";
pub fn release_bin(dir: &Path) -> Option<PathBuf> {
    ["paseo-tp", "paseo"]
        .map(|n| dir.join(format!("{n}{EXE}")))
        .into_iter()
        .find(|p| p.is_file())
}
pub fn ui_bin(dir: &Path) -> Option<PathBuf> {
    if cfg!(windows) {
        let p = dir.join("tpui.exe");
        return p.is_file().then_some(p);
    }
    ["tpui.AppImage", "tpui"]
        .map(|n| dir.join(n))
        .into_iter()
        .find(|p| p.is_file())
}
pub fn template(dir: &Path) -> Option<PathBuf> {
    ["turbopaseo.desktop", "tpui.desktop"]
        .map(|n| dir.join(n))
        .into_iter()
        .find(|p| p.is_file())
}
pub fn desktop_exec(link: &Path) -> String {
    let mut escaped = String::new();
    for ch in link.to_string_lossy().chars() {
        match ch {
            '"' | '\\' | '$' | '\u{60}' => escaped.push('\\'),
            '%' => escaped.push('%'),
            _ => {}
        }
        escaped.push(ch)
    }
    format!("Exec=\"{}\"", escaped.replace('\\', "\\\\"))
}
pub fn launcher(target: &Path, path: &Path) -> Result {
    #[cfg(unix)]
    {
        files::symlink(target, path)
    }
    #[cfg(windows)]
    {
        private(
            path,
            format!(
                "@echo off\r\nREM turbopaseo\r\n\"{}\" %*\r\n",
                target.display()
            ),
        )
    }
}
impl Paths {
    pub fn current(&self) -> Option<String> {
        let p = self.opt.join("current");
        #[cfg(windows)]
        let s = tag(&p)?;
        #[cfg(unix)]
        let s = fs::read_link(p).ok()?.into_os_string().into_string().ok()?;
        (Path::new(&s).file_name() == Some(s.as_ref()) && !s.is_empty()).then_some(s)
    }
    pub fn release(&self) -> Option<PathBuf> {
        self.current().map(|s| self.opt.join(s))
    }
    pub fn active(&self) -> PathBuf {
        if cfg!(windows) {
            self.release().unwrap_or_else(|| self.opt.clone())
        } else {
            self.opt.join("current")
        }
    }
    pub fn binary(&self) -> Option<PathBuf> {
        release_bin(&self.active())
    }
    pub fn tag(&self) -> Option<String> {
        tag(self.release()?.join(".tp-tag")).or_else(|| tag(self.opt.join("release")))
    }
    pub fn managed_ui(&self) -> Option<PathBuf> {
        self.current()
            .and_then(|_| ui_bin(&self.active()))
            .or_else(|| ui_bin(&self.opt.join("tpui")))
    }
    pub fn desktop(&self, legacy: bool) -> PathBuf {
        self.prefix.join("share/applications").join(if legacy {
            "tpui.desktop"
        } else {
            "turbopaseo.desktop"
        })
    }
    // Missing launchers can be created. An empty target belongs to someone else.
    pub fn target(&self, name: &str) -> Option<PathBuf> {
        let link = self.link(name);
        link.symlink_metadata().ok()?;
        #[cfg(unix)]
        let target = fs::read_link(link).ok().filter(|t| {
            if name == "tpui" {
                t.starts_with(&self.opt)
            } else {
                ["paseo", "paseo-tp"]
                    .iter()
                    .any(|n| *t == self.opt.join("current").join(n))
            }
        });
        #[cfg(windows)]
        let target = read(&link)
            .and_then(|s| {
                s.strip_prefix("@echo off\r\nREM turbopaseo\r\n\"")?
                    .strip_suffix("\" %*\r\n")
                    .map(PathBuf::from)
            })
            .filter(|t| {
                t.parent().and_then(Path::parent) == Some(&self.opt)
                    && t.file_name().is_some_and(|n| {
                        if name == "tpui" {
                            n == "tpui.exe"
                        } else {
                            n == "paseo-tp.exe" || n == "paseo.exe"
                        }
                    })
            });
        Some(target.unwrap_or_default())
    }
    pub fn check_link(&self) -> Result {
        if self.target("paseo-tp") == Some(PathBuf::new()) {
            return Err(error(
                "conflict",
                format!(
                    "{} exists and is not a turbopaseo link",
                    self.link("paseo-tp").display()
                ),
            )
            .hint("move it away first"));
        }
        Ok(())
    }
    pub fn link_paseo(&self) -> Result<bool> {
        let binary = self.required()?;
        let mut changed = false;
        for name in ["paseo-tp", "paseo"] {
            let link = self.link(name);
            match self.target(name) {
                Some(t) if t == binary => continue,
                Some(t) if t.as_os_str().is_empty() => {
                    warn(format!(
                        "left {}, not a turbopaseo link; the installed Paseo is {}",
                        link.display(),
                        self.link("paseo-tp").display()
                    ));
                    continue;
                }
                None if name == "paseo" && plugins::preserve(&self.home) => continue,
                _ => {}
            }
            launcher(&binary, &link)?;
            changed = true
        }
        Ok(changed)
    }
    fn remove_ui(&self) -> Result<bool> {
        let mut changed = false;
        if self
            .target("tpui")
            .is_some_and(|t| !t.as_os_str().is_empty())
        {
            fs::remove_file(self.link("tpui"))?;
            changed = true
        }
        if !cfg!(windows) {
            for path in [self.desktop(false), self.desktop(true)] {
                if read(&path).is_some_and(|s| s.contains(UI_MARK)) {
                    fs::remove_file(path)?;
                    changed = true
                }
            }
        }
        Ok(changed)
    }
    pub fn link_ui(&self) -> Result<bool> {
        self.link_ui_replacing_desktop(false)
    }
    pub fn link_ui_replacing_desktop(&self, replace_desktop: bool) -> Result<bool> {
        let Some(target) = self.managed_ui() else {
            return self.remove_ui();
        };
        let link = self.link("tpui");
        let current = self.target("tpui");
        if current == Some(PathBuf::new()) {
            warn(format!(
                "left {}, not a turbopaseo link; the installed one is {}",
                link.display(),
                target.display()
            ));
            return Ok(false);
        }
        let mut changed = current.as_ref() != Some(&target);
        if changed {
            launcher(&target, &link)?
        }
        let dir = target.parent().unwrap();
        if !cfg!(windows)
            && let Some(src) = template(dir)
        {
            let raw = fs::read_to_string(src)?;

            let exec = format!("{} %u", desktop_exec(&link));
            let icon = format!("Icon={}", dir.join("tpui.png").display());
            let mut body = raw
                .lines()
                .map(|line| {
                    if line.starts_with("Exec=") {
                        exec.as_str()
                    } else if line.starts_with("Icon=") {
                        icon.as_str()
                    } else {
                        line
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            body = format!("{}\n{UI_MARK}\n", body.trim_end_matches('\n'));
            let dest = self.desktop(false);
            let old = read(&dest);
            if replace_desktop || old
                .as_ref()
                .is_none_or(|v| v.contains(UI_MARK) && v != &body)
            {
                files::atomic(&dest, 0o644, |f| f.write_all(body.as_bytes()))?;
                changed = true
            }
            let legacy = self.desktop(true);
            if read(&legacy).is_some_and(|s| s.contains(UI_MARK)) {
                fs::remove_file(legacy)?;
                changed = true
            }
            #[cfg(target_os = "linux")]
            if (old.is_none() || old.as_ref().is_some_and(|v| v.contains(UI_MARK)))
                && raw.contains("x-scheme-handler/turbopaseo;")
            {
                url_handlers::register(dest.parent().unwrap());
            }
        }
        #[cfg(windows)]
        if let Err(err) = url_handlers::register(&target) {
            warn(err);
        }
        Ok(changed)
    }
    pub fn activate(&self, release: &str) -> Result {
        self.check_link()?;
        if let Some(prev) = self.current() {
            let path = self.opt.join(&prev).join(".tp-tag");
            if !path.exists()
                && let Some(t) = self.tag()
            {
                private(&path, format!("{t}\n"))?
            }
            if prev != release {
                private(&self.opt.join("previous"), format!("{prev}\n"))?
            }
        }
        let cur = self.opt.join("current");
        #[cfg(windows)]
        private(&cur, format!("{release}\n"))?;
        #[cfg(unix)]
        files::symlink(Path::new(release), &cur)?;
        let record = self.opt.join("release");
        if let Some(t) = tag(self.opt.join(release).join(".tp-tag")) {
            private(&record, format!("{t}\n"))?
        } else if record.exists() {
            fs::remove_file(record)?
        }
        self.link_paseo()?;
        self.link_ui()?;
        Ok(())
    }
    pub fn releases(&self) -> Vec<Json> {
        let current = self.current();
        let previous = tag(self.opt.join("previous"));
        let mut items = vec![];
        for path in list(&self.opt) {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.')
                || name == "current"
                || path.is_symlink()
                || !path.is_dir()
                || release_bin(&path).is_none()
            {
                continue;
            }
            let active = Some(name) == current.as_deref();
            let t = if active {
                self.tag()
            } else {
                tag(path.join(".tp-tag"))
            };
            if !active && t.is_none() && !(name.starts_with("paseo-") && name.contains("-porffor-"))
            {
                continue;
            }
            items.push((
                path.metadata().and_then(|m| m.modified()).ok(),
                json!({"directory":name,"tag":t,"active":active,"rollback":false}),
            ))
        }
        items.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.s("directory").cmp(a.1.s("directory")))
        });
        let mut rows = items.into_iter().map(|x| x.1).collect::<Vec<_>>();
        if let Some(i) = rows
            .iter()
            .position(|j| !j.yes("active") && Some(j.s("directory")) == previous.as_deref())
            .or_else(|| rows.iter().position(|j| !j.yes("active")))
        {
            rows[i]["rollback"] = json!(true)
        }
        rows
    }
}
pub fn used_paths() -> Result<Vec<PathBuf>> {
    if !cfg!(target_os = "linux") {
        return Err(error(
            "unsupported",
            "release cleanup requires Linux process inspection",
        ));
    }
    let mut paths = vec![];
    for e in fs::read_dir("/proc")? {
        let e = e?;
        let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        if let Some(exe) = status::executable(pid) {
            paths.push(exe);
            continue;
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::MetadataExt;
            let stat = e.path().join("stat");
            let uid = unsafe { libc::getuid() };
            if let Some(s) = read(&stat)
                && let Some((_, tail)) = s.rsplit_once(") ")
                && !tail.starts_with(['Z', 'X', 'I'])
                && stat.metadata().is_ok_and(|m| m.uid() == uid)
            {
                let exe_err = fs::read_link(e.path().join("exe")).err();
                if exe_err
                    .as_ref()
                    .is_some_and(|err| err.kind() == io::ErrorKind::NotFound)
                {
                    continue;
                }
                // Processes with elevated capabilities or PR_SET_DUMPABLE=0
                // (such as `systemd --user` or `ssh-agent`) deny readlink on
                // /proc/<pid>/exe even for the same UID, while leaving cmdline
                // readable. Skip them when /proc/self/exe works and cmdline
                // clearly belongs to another program.
                if exe_err
                    .as_ref()
                    .is_some_and(|err| err.kind() == io::ErrorKind::PermissionDenied)
                    && fs::read_link("/proc/self/exe").is_ok()
                {
                    let cmd = fs::read(e.path().join("cmdline")).unwrap_or_default();
                    let text = String::from_utf8_lossy(&cmd);
                    if !cmd.is_empty()
                        && !text.contains("turbopaseo")
                        && !text.contains("paseo")
                        && !text.contains("tpui")
                    {
                        continue;
                    }
                }
                return Err(error(
                    "unsupported",
                    format!("cannot inspect process {pid}; release usage is unknown"),
                ));
            }
        }
    }
    Ok(paths)
}
pub fn manage(c: &Cli, p: &Paths) -> Result {
    let dry = c.has("dry-run");
    let _lock = if dry || c.command == "releases" {
        None
    } else {
        Some(p.lock()?)
    };
    if c.command == "remove" {
        let installed = p.opt.exists();
        for name in ["paseo-tp", "paseo"] {
            if let Some(t) = p.target(name) {
                if t.as_os_str().is_empty() {
                    warn(format!(
                        "left {}, not a turbopaseo link",
                        p.link(name).display()
                    ))
                } else {
                    fs::remove_file(p.link(name))?
                }
            }
        }
        p.remove_ui()?;
        if installed {
            fs::remove_dir_all(&p.opt)?
        }
        return c.emit(
            json!({"path":p.opt,"changed":installed}),
            if installed {
                format!("removed {}; ~/.paseo and tp stay", p.opt.display())
            } else {
                format!("nothing to remove in {}", p.opt.display())
            },
        );
    }
    let mut items = p.releases();
    if c.command == "releases" {
        let text = items
            .iter()
            .map(|j| {
                [
                    j.s("directory"),
                    j.s("tag"),
                    if j.yes("active") {
                        "(active)"
                    } else if j.yes("rollback") {
                        "(rollback)"
                    } else {
                        ""
                    },
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
            })
            .collect::<Vec<_>>()
            .join("\n");
        return c.emit(
            json!({"items":items}),
            if text.is_empty() {
                "no retained releases"
            } else {
                &text
            },
        );
    }
    if c.command == "rollback" {
        let mut j = match c.get("tag") {
            None => items.iter().find(|j| j.yes("rollback")),
            Some(t) => items
                .iter()
                .find(|j| j["directory"] == t)
                .or_else(|| items.iter().find(|j| j.yes("active") && j["tag"] == t))
                .or_else(|| items.iter().find(|j| j["tag"] == t)),
        }
        .cloned()
        .ok_or_else(|| {
            error(
                "not_found",
                c.get("tag").map_or("no previous release".into(), |v| {
                    format!("no retained release matches {v}")
                }),
            )
            .hint("see: tp releases")
        })?;
        let changed = !j.yes("active");
        let label = j["tag"].as_str().unwrap_or(j.s("directory")).to_owned();
        if changed {
            p.activate(j.s("directory"))?;
            plugins::auto(c, p, &label)?;
            c.note("switch a running daemon with tp restart")
        }
        j["active"] = json!(true);
        j["rollback"] = json!(false);
        j["changed"] = json!(changed);
        return c.emit(j, format!("active release: {label}"));
    }
    items.retain(|j| !j.yes("active") && !j.yes("rollback"));
    if !items.is_empty() {
        let used = used_paths()?;
        let root = p.opt.canonicalize()?;
        items.retain(|j| {
            !used
                .iter()
                .any(|path| path.starts_with(root.join(j.s("directory"))))
        })
    }
    let mut text = vec![];
    for j in &items {
        let dir = j.s("directory");
        if !dry {
            fs::remove_dir_all(p.opt.join(dir))?
        }
        text.push(format!(
            "{} {dir}",
            if dry { "would remove" } else { "removed" }
        ))
    }
    if text.is_empty() {
        text.push("no releases eligible for cleanup".into())
    }
    c.emit(
        json!({"dry_run":dry,"items":items,"changed":!dry&&!items.is_empty()}),
        text.join("\n"),
    )
}
