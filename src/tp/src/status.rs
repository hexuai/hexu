use super::*;
mod skills;
use chrono::{DateTime, SecondsFormat, Utc};
use daemon::{basic, pid, release_of};
use std::io::{Seek, SeekFrom};
pub fn executable(pid: u32) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let path = fs::read_link(format!("/proc/{pid}/exe")).ok()?;
        Some(PathBuf::from(
            path.to_string_lossy().trim_end_matches(" (deleted)"),
        ))
    }
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "comm="])
            .output()
            .ok()?;
        let path = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        path.is_absolute().then_some(path)
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::*};
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return None;
            }
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(h);
            if ok == 0 {
                return None;
            }
        }
        Some(std::ffi::OsString::from_wide(&buf[..len as usize]).into())
    }
}
pub fn listener(endpoint: &str, pid: Option<u32>, worker: Option<u32>) -> &'static str {
    if !cfg!(target_os = "linux") || endpoint.starts_with('/') || endpoint.starts_with("unix:") {
        return "unknown";
    }
    let Some(port) = endpoint
        .rsplit_once(':')
        .and_then(|x| x.1.parse::<u16>().ok())
        .filter(|n| *n > 0)
    else {
        return "unknown";
    };
    let mut sockets = vec![];
    for table in ["tcp", "tcp6"] {
        let Some(body) = read(format!("/proc/net/{table}")) else {
            return "unknown";
        };
        for line in body.lines().skip(1) {
            let f = line.split_whitespace().collect::<Vec<_>>();
            if f.len() >= 10 && f[3] == "0A" && f[1].ends_with(&format!(":{port:04X}")) {
                sockets.push(PathBuf::from(format!("socket:[{}]", f[9])))
            }
        }
    }
    if sockets.is_empty() {
        return "no_listener";
    }
    let Some(pid) = pid else { return "occupied" };
    let mut ids = vec![pid];
    if let Some(w) = worker {
        ids.push(w)
    } else if let Some(children) = read(format!("/proc/{pid}/task/{pid}/children")) {
        ids.extend(
            children
                .split_whitespace()
                .filter_map(|s| s.parse::<u32>().ok()),
        )
    }
    for id in ids {
        for fd in files::list(format!("/proc/{id}/fd")) {
            if let Ok(path) = fs::read_link(fd) {
                sockets.retain(|v| v != &path)
            }
        }
    }
    if sockets.is_empty() {
        "daemon"
    } else {
        "unverified"
    }
}
#[derive(Default)]
struct Metrics {
    start: Option<i64>,
    uptime: Option<i64>,
    rss: Option<u64>,
    swap: Option<u64>,
    cpu: Option<f64>,
    threads: Option<u64>,
    fds: Option<u64>,
}
#[cfg(target_os = "linux")]
fn metrics(id: u32) -> Metrics {
    let dir = PathBuf::from(format!("/proc/{id}"));
    let stat = read(dir.join("stat")).unwrap_or_default();
    let status = read(dir.join("status")).unwrap_or_default();
    let vals = stat
        .rsplit_once(") ")
        .map_or("", |x| x.1)
        .split_whitespace()
        .collect::<Vec<_>>();
    let val = |i: usize| vals.get(i).and_then(|s| s.parse::<u64>().ok());
    let number = |k: &str| {
        status.lines().find_map(|l| {
            l.strip_prefix(k)?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
    };
    let start = val(19).map(|v| v as i64 * 10);
    let up = read("/proc/uptime").and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok());
    let boot = read("/proc/stat").and_then(|s| {
        s.lines()
            .find_map(|l| l.strip_prefix("btime ")?.parse::<i64>().ok())
    });
    let uptime = start
        .zip(up)
        .map(|(t, u)| (u - t as f64 / 1000.).max(0.) as i64);
    Metrics {
        start: start
            .zip(boot)
            .map(|(t, b)| b * 1000 + t)
            .or_else(|| uptime.map(|u| Utc::now().timestamp_millis() - u * 1000)),
        uptime,
        rss: number("VmRSS:").map(|n| n * 1024),
        swap: number("VmSwap:").map(|n| n * 1024),
        cpu: val(11).zip(val(12)).map(|(a, b)| (a + b) as f64 / 100.),
        threads: number("Threads:").or_else(|| val(17)),
        fds: fs::read_dir(dir.join("fd"))
            .ok()
            .map(|it| it.count() as u64),
    }
}
#[cfg(target_os = "macos")]
fn metrics(id: u32) -> Metrics {
    let Ok(o) = Command::new("ps")
        .args(["-p", &id.to_string(), "-o", "etime=,rss=,time=,lstart="])
        .env("LC_ALL", "C")
        .output()
    else {
        return Metrics::default();
    };
    let text = String::from_utf8_lossy(&o.stdout);
    let mut parts = text.split_whitespace();
    let duration = |v: &str| {
        let (days, time) = v.split_once('-').unwrap_or(("0", v));
        let mut sec = 0.;
        for n in time.split(':') {
            sec = sec * 60. + n.parse::<f64>().ok()?
        }
        Some(sec + days.parse::<f64>().ok()? * 86400.)
    };
    let uptime = parts.next().and_then(duration).map(|s| s as i64);
    let rss = parts
        .next()
        .and_then(|v| v.parse::<u64>().ok())
        .map(|n| n * 1024);
    let cpu = parts.next().and_then(duration);
    let start = chrono::NaiveDateTime::parse_from_str(
        &parts.collect::<Vec<_>>().join(" "),
        "%a %b %e %T %Y",
    )
    .ok()
    .and_then(|d| d.and_local_timezone(chrono::Local).earliest())
    .map(|d| d.timestamp_millis());
    Metrics {
        uptime,
        rss,
        cpu,
        start,
        ..Default::default()
    }
}
#[cfg(windows)]
fn metrics(id: u32) -> Metrics {
    let script = format!(
        r#"$p=Get-Process -Id {id} -ErrorAction SilentlyContinue; if ($p) {{ @{{start=$p.StartTime.ToUniversalTime().ToString('o'); rss=$p.WorkingSet64; cpu=$p.CPU; threads=$p.Threads.Count}} | ConvertTo-Json -Compress }}"#
    );
    let j = files::run(
        Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script]),
        5,
    )
    .ok()
    .and_then(|o| serde_json::from_slice::<Json>(&o.stdout).ok())
    .unwrap_or_default();
    Metrics {
        start: timestamp(j.s("start")),
        rss: j["rss"].as_u64(),
        cpu: j["cpu"].as_f64(),
        threads: j["threads"].as_u64(),
        ..Default::default()
    }
}
fn timestamp(s: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.timestamp_millis())
}
fn url(listen: &str) -> Option<String> {
    let s = listen.trim();
    if s.starts_with('/') || s.starts_with("unix:") || s.contains('@') {
        return None;
    }
    if s.starts_with("http://") || s.starts_with("https://") {
        let uri = s.parse::<ureq::http::Uri>().ok()?;
        if uri.port_u16() == Some(0) {
            return None;
        }
        return Some(format!(
            "{}://{}/api/health",
            uri.scheme_str()?,
            uri.authority()?
        ));
    }
    let (host, port) = s.rsplit_once(':')?;
    if port.parse::<u16>().ok()? == 0
        || host.contains(['?', '/', '#', '\\'])
        || host.contains(char::is_whitespace)
        || host.is_empty()
    {
        return None;
    }
    let host = match host {
        "[::]" => "[::1]",
        "0.0.0.0" => "127.0.0.1",
        v if v.contains(':') && !v.starts_with('[') => return None,
        v => v,
    };
    Some(format!("http://{host}:{port}/api/health"))
}
pub fn health(j: &Json, timeout: Duration) -> (&'static str, Option<u64>, Option<String>) {
    let Some(addr) = url(j.s("listen")) else {
        return match j.s("connectedDaemon") {
            "reachable" if !j["listen"].is_null() => ("healthy", None, None),
            "unreachable" if !j["listen"].is_null() => {
                ("unresponsive", None, Some("unreachable".into()))
            }
            _ => ("not_ready", None, None),
        };
    };
    let start = Instant::now();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .proxy(None)
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build()
        .into();
    let result = agent
        .get(&addr)
        .header("accept", "application/json")
        .header("user-agent", "tp")
        .call();
    let elapsed = Some(start.elapsed().as_millis() as u64);
    match result {
        Err(_) if addr.starts_with("https://") && j["connectedDaemon"] == "reachable" => {
            ("healthy", None, None)
        }
        Err(e) => (
            "unresponsive",
            None,
            Some(if matches!(e, ureq::Error::Timeout(_)) {
                "timeout".into()
            } else {
                e.to_string()
            }),
        ),
        Ok(r) if !r.status().is_success() => (
            "unresponsive",
            elapsed,
            Some(format!("HTTP {}", r.status().as_u16())),
        ),
        Ok(mut r) => match r.body_mut().read_to_string() {
            Err(_) => ("unresponsive", None, Some("timeout".into())),
            Ok(s) => match serde_json::from_str::<Json>(&s) {
                Ok(payload) if payload["status"] == "ok" || payload.yes("ok") => {
                    ("healthy", elapsed, None)
                }
                Ok(_) => (
                    "unresponsive",
                    elapsed,
                    Some("unexpected health payload".into()),
                ),
                Err(_) => ("unresponsive", elapsed, Some("invalid health JSON".into())),
            },
        },
    }
}
fn detail(j: &Json, version: Option<&str>) -> Json {
    let mut d = basic(j);
    let mut extra = json!({
        "status": "stopped",
        "version": null,
        "executable": null,
        "worker_pid": null,
        "uptime_seconds": null,
        "started_at": null,
        "rss_bytes": null,
        "swap_bytes": null,
        "cpu_seconds": null,
        "threads": null,
        "open_fds": null,
        "health_latency_ms": null,
        "health_error": null,
        "server_id": null,
        "hostname": null,
        "connected": null,
        "relay_state": null,
        "providers_available": null,
        "providers_total": null,
    });
    if let Some(id) = pid(j) {
        let worker = j["workerPid"].as_u64().filter(|n| *n > 0).map(|n| n as u32);
        let m = metrics(id);
        let w = worker.filter(|v| *v != id).map(metrics).unwrap_or_default();
        let start = m.start.or_else(|| timestamp(j.s("startedAt")));
        let uptime = m
            .uptime
            .or_else(|| start.map(|s| ((Utc::now().timestamp_millis() - s) / 1000).max(0)));
        let sum = |a: Option<u64>, b: Option<u64>| a.or(b).map(|_| a.unwrap_or(0) + b.unwrap_or(0));
        let (state, latency, err) = health(j, Duration::from_millis(250));
        let providers = j["providers"].as_array();
        extra = json!({
            "status": state,
            "version": j["daemonVersion"].as_str().map(str::trim).filter(|s|!s.is_empty()).or(version),
            "executable": executable(id).or_else(||worker.and_then(executable)),
            "worker_pid": worker,
            "uptime_seconds": uptime,
            "started_at": start.and_then(DateTime::from_timestamp_millis).map(|s|s.to_rfc3339_opts(SecondsFormat::Millis,true)),
            "rss_bytes": sum(m.rss,w.rss),
            "swap_bytes": sum(m.swap,w.swap),
            "cpu_seconds": m.cpu.or(w.cpu).map(|_|((m.cpu.unwrap_or(0.)+w.cpu.unwrap_or(0.))*100.).round()/100.),
            "threads": sum(m.threads,w.threads),
            "open_fds": sum(m.fds,w.fds),
            "health_latency_ms": latency,
            "health_error": err,
            "server_id": j["serverId"].as_str(),
            "hostname": j["hostname"].as_str(),
            "connected": j["connectedDaemon"].as_str(),
            "relay_state": j["relay"]["state"].as_str().filter(|_|j["relay"].yes("enabled")),
            "providers_available": providers.map(|v|v.iter().filter(|p|p.yes("available")).count()),
            "providers_total": providers.map(Vec::len),
        });
    }
    d.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    d
}
fn warning(path: Option<&Path>) -> Option<String> {
    let s = path?.to_string_lossy().to_lowercase().replace('\\', "/");
    if s.contains("/turbopaseo/")
        || !matches!(
            s.rsplit('/').next()?.trim_end_matches(".exe"),
            "node" | "nodejs" | "paseo"
        )
    {
        return None;
    }
    Some(format!(
        "Warning: {}",
        env!("TP_STANDARD_NOTICE").replace("\\n", "\n")
    ))
}
fn uptime(s: u64) -> String {
    let (d, h, m, sec) = (s / 86400, s / 3600 % 24, s / 60 % 60, s % 60);
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else if h > 0 {
        format!("{h}h {m}m {sec}s")
    } else if m > 0 {
        format!("{m}m {sec}s")
    } else {
        format!("{sec}s")
    }
}
fn bytes(n: u64) -> String {
    let m = n as f64 / 1048576.;
    if m >= 1024. {
        format!("{:.1} GB", m / 1024.)
    } else if m >= 100. {
        format!("{} MB", m.round())
    } else if m >= 1. {
        format!("{m:.1} MB")
    } else if n >= 1024 {
        format!("{} KB", (m * 1024.).round())
    } else {
        format!("{n} B")
    }
}
#[derive(Clone, Copy)]
struct Style {
    color: bool,
}

impl Style {
    fn detect() -> Self {
        let color = io::stdout().is_terminal()
            && env::var_os("NO_COLOR").is_none()
            && env::var("TERM").as_deref() != Ok("dumb");
        Self { color }
    }
    fn paint(&self, code: &str, text: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }
    fn bold(&self, text: &str) -> String {
        self.paint("1", text)
    }
    fn dim(&self, text: &str) -> String {
        self.paint("2", text)
    }
    fn green(&self, text: &str) -> String {
        self.paint("32", text)
    }
    fn yellow(&self, text: &str) -> String {
        self.paint("33", text)
    }
    fn red(&self, text: &str) -> String {
        self.paint("31", text)
    }
}

fn short_path(path: &Path) -> String {
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    if let Some(home) = home
        && let Ok(rest) = path.strip_prefix(&home)
    {
        if rest.as_os_str().is_empty() {
            return "~".into();
        }
        return format!("~/{}", rest.display());
    }
    path.display().to_string()
}

fn kv(s: Style, key: &str, val: &str) -> String {
    let padded = format!("{key:<10}");
    format!("  {}  {val}", s.dim(&padded))
}

fn runtime_rows(
    s: Style,
    p: &Paths,
    d: &Json,
    installed_tag: Option<&str>,
) -> Vec<(String, String)> {
    let mut rows = vec![];
    let mut host = vec![];
    if !d.s("hostname").is_empty() {
        host.push(s.bold(d.s("hostname")));
    }
    if !d.s("server_id").is_empty() {
        host.push(s.dim(d.s("server_id")));
    }
    if let Some(v) = d["version"].as_str() {
        host.push(format!("v{v}"));
    }
    if !host.is_empty() {
        rows.push(("Host".into(), host.join(&s.dim(" · "))));
    }

    let mut proc_parts = vec![format!("PID {}", d["pid"])];
    if let Some(w) = d["worker_pid"].as_u64().filter(|n| d["pid"] != *n) {
        proc_parts.push(format!("worker {w}"));
    }
    if let Some(n) = d["uptime_seconds"].as_u64() {
        let since = DateTime::parse_from_rfc3339(d.s("started_at"))
            .ok()
            .map_or(String::new(), |t| {
                format!(
                    " {}",
                    s.dim(&format!(
                        "(since {})",
                        t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S")
                    ))
                )
            });
        proc_parts.push(format!("up {}{since}", uptime(n)));
    }
    rows.push(("Process".into(), proc_parts.join(&s.dim(" · "))));

    let mut rt = vec![];
    if let Some(n) = d["providers_total"].as_u64() {
        rt.push(format!("{}/{n} providers", d["providers_available"]));
    }
    if let Some(state) = d["relay_state"].as_str() {
        let label = format!("relay {state}");
        rt.push(if state == "connected" {
            s.green(&label)
        } else {
            s.yellow(&label)
        });
    }
    if !rt.is_empty() {
        rows.push(("Runtime".into(), rt.join(&s.dim(" · "))));
    }

    let mut res = vec![];
    if let Some(n) = d["rss_bytes"].as_u64() {
        res.push(format!("{} RSS", bytes(n)));
    }
    if let Some(n) = d["swap_bytes"].as_u64().filter(|n| *n > 0) {
        res.push(format!("{} swap", bytes(n)));
    }
    if let Some(n) = d["cpu_seconds"].as_f64() {
        let cpu = if n < 60. {
            format!("{n:.1}s")
        } else {
            uptime(n as u64)
        };
        res.push(format!("{cpu} CPU"));
    }
    if let Some(n) = d["threads"].as_u64() {
        res.push(format!("{n} thread{}", if n == 1 { "" } else { "s" }));
    }
    if let Some(n) = d["open_fds"].as_u64() {
        res.push(format!("{n} FDs"));
    }
    if !res.is_empty() {
        rows.push(("Resources".into(), res.join(&s.dim(" · "))));
    }

    if d["limits"].is_object() {
        rows.push(("Limits".into(), daemon::limits_text(&d["limits"])));
    }

    if let Some(exe) = d["executable"].as_str() {
        let exe_path = Path::new(exe);
        let running_rel = release_of(p, exe_path);
        let active_rel = p.current();
        let mut val = s.dim(&short_path(exe_path));
        if running_rel.is_some() && active_rel.is_some() && running_rel != active_rel {
            let note = match installed_tag {
                Some(t) => format!(" (older than installed {t}; run tp restart)"),
                None => " (older than installed release; run tp restart)".into(),
            };
            val.push_str(&s.yellow(&note));
        }
        rows.push(("Binary".into(), val));
    }
    rows
}

fn format_status(
    s: Style,
    p: &Paths,
    cfg: &settings::DaemonConfig,
    path: Option<&Path>,
    tag: Option<&str>,
    version: Option<&str>,
    target: Option<&Path>,
    ui: Option<(&Path, Option<&str>)>,
    service: &Json,
    d: Option<&Json>,
) -> String {
    let mut out = vec![];
    let header = match d {
        Some(j) if j.yes("running") => {
            let listen = j["listen"].as_str().unwrap_or(&cfg.endpoint);
            match j.s("status") {
                "healthy" => {
                    let lat = j["health_latency_ms"]
                        .as_u64()
                        .map_or(String::new(), |v| format!(" ({v}ms)"));
                    format!(
                        "{} {}  {}{}{}",
                        s.green("●"),
                        s.bold("TurboPaseo"),
                        s.green("healthy"),
                        s.dim(&lat),
                        s.dim(&format!(" · {listen}"))
                    )
                }
                "unresponsive" => format!(
                    "{} {}  {}{}",
                    s.red("●"),
                    s.bold("TurboPaseo"),
                    s.red(&format!("unresponsive: {}", j.s("health_error"))),
                    s.dim(&format!(" · {listen}"))
                ),
                _ => format!(
                    "{} {}  {}{}",
                    s.yellow("●"),
                    s.bold("TurboPaseo"),
                    s.yellow("starting"),
                    s.dim(&format!(" · {listen}"))
                ),
            }
        }
        Some(_) => format!(
            "{} {}  {}{}",
            s.dim("○"),
            s.bold("TurboPaseo"),
            s.dim("stopped"),
            s.dim(&format!(" · {}", cfg.endpoint))
        ),
        None => format!(
            "{} {}  {}",
            s.yellow("○"),
            s.bold("TurboPaseo"),
            s.yellow("not installed")
        ),
    };
    out.push(header);

    out.push(String::new());
    out.push(s.bold("Daemon"));
    match d {
        Some(j) if j.yes("running") => {
            for (k, v) in runtime_rows(s, p, j, tag) {
                out.push(kv(s, &k, &v));
            }
        }
        Some(_) => {
            out.push(kv(s, "Endpoint", &cfg.endpoint));
        }
        None => {
            out.push(kv(s, "Endpoint", &cfg.endpoint));
        }
    }
    if service.is_object() {
        let meta = ["manager", "enabled", "active"]
            .iter()
            .filter_map(|k| service[*k].as_str())
            .collect::<Vec<_>>()
            .join(" · ");
        let val = format!("{} {}", service.s("unit"), s.dim(&format!("({meta})")));
        out.push(kv(s, "Service", &val));
    }
    out.push(kv(s, "Home", &short_path(&p.home)));

    let notice = match d {
        Some(j) if j.yes("running") => warning(j["executable"].as_str().map(Path::new)),
        None => unmanaged(p),
        _ => None,
    };
    if let Some(w) = notice {
        out.push(kv(s, "Note", &s.yellow(&w)));
    }

    out.push(String::new());
    out.push(s.bold("Installed"));
    out.push(kv(s, "tp", VERSION));
    if let Some(path) = path {
        let t = tag.unwrap_or("unknown");
        let label = version
            .filter(|v| !t.contains(*v))
            .map_or(String::new(), |v| format!(" ({v})"));
        out.push(kv(
            s,
            "paseo-tp",
            &format!("{t}{label}  {}", s.dim(&short_path(path))),
        ));
    } else {
        out.push(kv(
            s,
            "paseo-tp",
            &format!(
                "{}  {}",
                s.yellow("not installed"),
                s.dim(&short_path(&p.prefix))
            ),
        ));
    }
    if let Some((ui_path, ui_tag)) = ui {
        let display = if fs::read_link(p.link("tpui")).ok().as_deref() == Some(ui_path) {
            p.link("tpui")
        } else {
            ui_path.to_path_buf()
        };
        let val = match ui_tag {
            Some(t) => format!("{t}  {}", s.dim(&short_path(&display))),
            None => s.dim(&short_path(&display)),
        };
        out.push(kv(s, "tpui", &val));
    }
    let link = p.link("paseo-tp");
    let link_val = match target {
        Some(t) => format!("{} -> {}", short_path(&link), short_path(t)),
        None => format!("{} -> {}", short_path(&link), s.yellow("missing")),
    };
    out.push(kv(s, "Link", &s.dim(&link_val)));

    out.join("\n")
}

fn doctor(c: &Cli, p: &Paths, cfg: settings::DaemonConfig) -> Result {
    let mut issues: Vec<_> = cfg.issue.into_iter().collect();
    let bin = p.binary();
    let observed = if let Some(b) = &bin {
        let observed = daemon::observe(p)
            .map_err(|_| issues.push("could not read the daemon status".into()))
            .ok();
        for name in ["paseo-tp", "paseo"] {
            let target = p.target(name);
            if target.as_ref() != Some(b) && !(name == "paseo" && target == Some(PathBuf::new())) {
                issues.push(format!(
                    "Paseo launcher missing, broken or points outside this release: {}",
                    p.link(name).display()
                ))
            }
        }
        if let Some(ui) = p.managed_ui() {
            if !p.link("tpui").exists() {
                issues.push(format!(
                    "desktop launcher missing or broken: {}",
                    p.link("tpui").display()
                ))
            }
            if !cfg!(windows)
                && install::template(ui.parent().unwrap()).is_some()
                && !p.desktop(false).exists()
            {
                issues.push(format!(
                    "desktop menu entry missing: {}",
                    p.desktop(false).display()
                ))
            }
        }
        observed
    } else {
        issues.push("Paseo is not installed".into());
        None
    };
    let d = observed.as_ref().map(basic);
    let j = observed.as_ref().unwrap_or(&Json::Null);
    let id = pid(j);
    let worker = j["workerPid"].as_u64().map(|n| n as u32);
    let exe = id.and_then(executable);
    let worker_exe = worker.and_then(executable);
    let endpoint = d
        .as_ref()
        .and_then(|j| j["listen"].as_str())
        .unwrap_or(&cfg.endpoint);
    let running = exe.as_deref().and_then(|v| release_of(p, v));
    let w = worker_exe.as_deref().and_then(|v| release_of(p, v));
    let active = p.current();
    if j.yes("desktopManaged") || exe.is_some() && running.is_none() {
        let running = exe
            .as_ref()
            .map_or("The running executable is unknown.".into(), |e| {
                format!("The daemon runs {}.", e.display())
            });
        let owner = if j.yes("desktopManaged") {
            "the desktop app that manages it"
        } else {
            "its current launcher or service"
        };
        issues.push(format!("The daemon belongs to another installation. {running} This tp uses prefix {} and loads releases from {}. To restart when work can pause, stop the daemon with {owner}, then run tp start for the same home. A reload only replaces the worker.",p.prefix.display(),p.opt.display()))
    } else if let Some(worker) = &w
        && w != active
    {
        issues.push(format!("daemon worker is running {worker}; run tp restart to switch releases (or tp reload for worker hot-reload)"))
    } else if let Some(r) = &running
        && running != active
        && w.is_none()
    {
        issues.push(format!(
            "daemon is running {r}; run tp restart to switch releases"
        ))
    }
    let listener = listener(endpoint, id, worker);
    if listener == "occupied" {
        issues.push(
            if observed.is_some() {
                "the configured port is already in use"
            } else {
                "the configured port has a listener"
            }
            .into(),
        )
    }
    if listener == "unverified" {
        issues.push("could not confirm all listeners on the port belong to this daemon".into())
    }
    if j["connectedDaemon"] == "unreachable" {
        issues.push("the daemon endpoint is unreachable".into())
    }
    if id.is_some() && j["listen"].is_null() {
        issues.push("the daemon has not published a ready endpoint".into())
    }
    if cfg!(target_os = "linux")
        && id.is_some()
        && cfg.data["daemon"]["workspaceSandbox"]["mode"] == "cgroup"
        && d.as_ref()
            .is_some_and(|v| v["limits"]["workspaces_active"].is_null())
    {
        issues.push("workspace-sandbox is set to cgroup, but the running daemon has no delegated workspaces cgroup; run tp restart".into())
    }
    let tag = bin.as_ref().and_then(|_| p.tag());
    if let Some(release) = bin.as_deref().and_then(Path::parent) {
        issues.extend(skills::outdated(release));
    }
    let checks = computer_use::checks();
    let mut msg = format!(
        "prefix: {}\nrelease: {}\nhome: {}\nconfigured endpoint: {}\ntarget endpoint: {endpoint}\nlistener ownership: {listener}\ndaemon executable: {}",
        p.prefix.display(),
        tag.as_deref().or(active.as_deref()).unwrap_or("none"),
        p.home.display(),
        cfg.endpoint,
        exe.as_ref()
            .map_or("unknown".into(), |e| e.display().to_string())
    );
    if let Some(worker) = &worker_exe {
        msg += &format!("\nworker executable: {}", worker.display())
    }
    if let Some(d) = &d {
        msg += &format!("\n{}", daemon::text(d))
    }
    let notice = if bin.is_none() {
        unmanaged(p)
    } else {
        warning(exe.as_deref())
    };
    for line in notice.iter().chain(&issues) {
        msg += "\n";
        msg += line
    }
    msg += "\n";
    msg += &computer_use::text(&checks);
    c.emit(
        json!({
            "prefix": p.prefix,
            "tag": tag,
            "home": p.home,
            "endpoint": endpoint,
            "configured_endpoint": cfg.endpoint,
            "daemon": d,
            "executable": exe,
            "worker_executable": worker_exe,
            "listener": listener,
            "issues": issues,
            "computer_use": checks,
        }),
        msg,
    )
}
fn unmanaged(p: &Paths) -> Option<String> {
    warning(executable(pid(&ws::lock(&p.home)?)?).as_deref())
}
fn logs(c: &Cli, path: &Path) -> Result {
    if !path.is_file() {
        return Err(
            error("not_found", format!("no daemon log at {}", path.display()))
                .hint("run tp doctor to check the selected daemon home and log path"),
        );
    }
    let mut file = fs::File::open(path)?;
    let mut stat = file.metadata()?;
    let mut pos = stat.len();
    let mut buf = vec![0; 65536];
    let n = c
        .get("lines")
        .unwrap_or("100")
        .parse::<usize>()
        .unwrap_or(100);
    let mut breaks = 0;
    while pos > 0 && n > 0 && breaks <= n {
        let len = pos.min(65536) as usize;
        pos -= len as u64;
        file.seek(SeekFrom::Start(pos))?;
        file.read_exact(&mut buf[..len])?;
        breaks += buf[..len].iter().filter(|&&b| b == 10).count()
    }
    file.seek(SeekFrom::Start(pos))?;
    let mut pending = vec![];
    file.read_to_end(&mut pending)?;
    let mut skip = pending.len();
    if skip > 0 && pending[skip - 1] == 10 && n > 0 {
        skip -= 1
    }
    let mut lines = n;
    while skip > 0 && lines > 0 {
        skip -= 1;
        if pending[skip] == 10 {
            lines -= 1;
            if lines == 0 {
                skip += 1
            }
        }
    }
    pending.drain(..skip);
    let emit = |text: &str| -> Result {
        if c.json {
            c.emit(json!({"path":path,"text":text}), "")
        } else {
            let mut out = io::stdout().lock();
            out.write_all(text.as_bytes())?;
            out.flush()?;
            Ok(())
        }
    };
    let follow = c.has("follow");
    let mut first = true;
    loop {
        let mut end = pending.len();
        if follow
            && let Err(e) = std::str::from_utf8(&pending)
            && e.error_len().is_none()
        {
            end = e.valid_up_to()
        }
        if first || end > 0 {
            emit(&String::from_utf8_lossy(&pending[..end]))?;
            pending.drain(..end);
            first = false
        }
        if !follow {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(250));
        if let Ok(next) = fs::metadata(path) {
            #[cfg(unix)]
            let changed = {
                use std::os::unix::fs::MetadataExt;
                stat.dev() != next.dev() || stat.ino() != next.ino()
            };
            #[cfg(windows)]
            let changed = stat.created().ok() != next.created().ok();
            if changed || next.len() < file.stream_position()? {
                if !pending.is_empty() {
                    emit(&String::from_utf8_lossy(&pending))?;
                    pending.clear()
                }
                file = fs::File::open(path)?;
                stat = next
            }
        }
        let count = file.read(&mut buf)?;
        pending.extend_from_slice(&buf[..count])
    }
}
pub fn run(c: &Cli, p: &Paths) -> Result {
    let cfg = settings::daemon(&p.home);
    if c.command == "logs" {
        if let Some(e) = cfg.issue {
            return Err(settings::daemon_config_error(e));
        }
        return logs(c, &cfg.log);
    }
    if c.command == "doctor" {
        return doctor(c, p, cfg);
    }
    let bin = p.binary();
    let path = bin
        .as_ref()
        .map(|_| p.release().unwrap_or_else(|| p.active()));
    let tag = path.as_ref().and_then(|_| p.tag());
    let version = path
        .as_ref()
        .and_then(|p| read(p.join("package.json")))
        .and_then(|s| serde_json::from_str::<Json>(&s).ok())
        .map(|v| v.s("version").trim().to_owned())
        .filter(|s| !s.is_empty());
    let d = if bin.is_some() {
        Some(detail(&daemon::observe(p)?, version.as_deref()))
    } else {
        None
    };
    let target = p.target("paseo-tp").filter(|p| !p.as_os_str().is_empty());
    let ui = updates::installed_ui(p);
    let service = service::status(|| d.as_ref().and_then(|daemon| daemon["running"].as_bool()));
    let link = p.link("paseo-tp");
    let text = format_status(
        Style::detect(),
        p,
        &cfg,
        path.as_deref(),
        tag.as_deref(),
        version.as_deref(),
        target.as_deref(),
        ui.as_ref().map(|u| (u.path.as_path(), u.tag.as_deref())),
        &service,
        d.as_ref(),
    );
    c.emit(
        json!({
            "tp_version": VERSION,
            "tag": tag,
            "version": version,
            "path": path,
            "link": link,
            "link_target": target,
            "tpui": ui.as_ref().map(|u|&u.path),
            "tpui_tag": ui.as_ref().and_then(|u|u.tag.as_ref()),
            "home": p.home,
            "configured_endpoint": cfg.endpoint,
            "service": service,
            "daemon": d,
        }),
        text,
    )?;
    if bin.is_none() {
        c.note("install it with: tp install")
    } else if !d.as_ref().unwrap().yes("running") {
        c.note("start the daemon with: tp start")
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn test_paths() -> Paths {
        Paths {
            prefix: PathBuf::from("/opt"),
            opt: PathBuf::from("/opt/turbopaseo"),
            bin: PathBuf::from("/usr/local/bin"),
            home: PathBuf::from("/home/tester/.paseo"),
        }
    }
    fn test_cfg() -> settings::DaemonConfig {
        settings::DaemonConfig {
            data: Json::Null,
            endpoint: "127.0.0.1:6767".into(),
            log: PathBuf::from("/home/tester/.paseo/daemon.log"),
            issue: None,
        }
    }
    #[test]
    fn health_urls() {
        assert_eq!(url("[::]:6767").unwrap(), "http://[::1]:6767/api/health");
        assert!(url("unix:///x").is_none());
        assert!(url("http://foo@host").is_none())
    }
    #[test]
    fn notice() {
        assert!(
            warning(Some(Path::new("/usr/bin/node")))
                .unwrap()
                .contains("Unavailable on Standard Paseo")
        );
        assert!(warning(Some(Path::new("/opt/turbopaseo/bin/paseo"))).is_none())
    }
    #[test]
    fn format_running_plain() {
        let p = test_paths();
        let cfg = test_cfg();
        let d = json!({
            "running": true,
            "status": "healthy",
            "health_latency_ms": 1,
            "listen": "127.0.0.1:6767",
            "hostname": "speedy3.lan",
            "server_id": "srv_abc",
            "version": "0.23.2",
            "pid": 16357,
            "worker_pid": 1950397,
            "uptime_seconds": 3665,
            "providers_available": 11,
            "providers_total": 11,
            "relay_state": "connected",
            "rss_bytes": 1_800_000_000u64,
            "swap_bytes": 867_000_000u64,
            "cpu_seconds": 2668.0,
            "threads": 37,
            "open_fds": 162,
            "executable": "/opt/turbopaseo/paseo-0.23.0-porffor-linux-x64/paseo-daemon",
        });
        let svc = json!({
            "unit": "paseo.service",
            "manager": "systemd",
            "enabled": "enabled",
            "active": "inactive",
        });
        let ui = (
            Path::new("/opt/turbopaseo/paseo-0.23.2/tpui"),
            Some("tpui-v1.1.14"),
        );
        let out = format_status(
            Style { color: false },
            &p,
            &cfg,
            Some(Path::new("/opt/turbopaseo/paseo-0.23.2")),
            Some("v0.23.2-tp-11"),
            Some("0.23.2"),
            Some(Path::new("/opt/turbopaseo/current/paseo-tp")),
            Some(ui),
            &svc,
            Some(&d),
        );
        assert!(out.starts_with("● TurboPaseo  healthy (1ms) · 127.0.0.1:6767\n"));
        assert!(out.contains("\nDaemon\n"));
        assert!(out.contains("Host        speedy3.lan · srv_abc · v0.23.2"));
        assert!(out.contains("Process     PID 16357 · worker 1950397 · up 1h 1m 5s"));
        assert!(out.contains("Runtime     11/11 providers · relay connected"));
        assert!(out.contains("Resources   "));
        assert!(out.contains("Service     paseo.service (systemd · enabled · inactive)"));
        assert!(out.contains("\nInstalled\n"));
        assert!(out.contains("paseo-tp    v0.23.2-tp-11  /opt/turbopaseo/paseo-0.23.2"));
        assert!(out.contains("tpui        tpui-v1.1.14  /opt/turbopaseo/paseo-0.23.2/tpui"));
        assert!(!out.contains("\x1b["));
    }
    #[test]
    fn format_stopped_and_color() {
        let p = test_paths();
        let cfg = test_cfg();
        let d = json!({ "running": false });
        let out = format_status(
            Style { color: true },
            &p,
            &cfg,
            Some(Path::new("/opt/turbopaseo/paseo-0.23.2")),
            Some("v0.23.2-tp-11"),
            Some("0.23.2"),
            None,
            None,
            &Json::Null,
            Some(&d),
        );
        assert!(out.contains("\x1b["));
        assert!(out.contains("stopped"));
        assert!(out.contains("Endpoint"));
        assert!(out.contains("missing"));
    }
    #[test]
    fn format_not_installed() {
        let p = test_paths();
        let cfg = test_cfg();
        let out = format_status(
            Style { color: false },
            &p,
            &cfg,
            None,
            None,
            None,
            None,
            None,
            &Json::Null,
            None,
        );
        assert!(out.starts_with("○ TurboPaseo  not installed\n"));
        assert!(out.contains("paseo-tp    not installed  /opt"));
    }
}
