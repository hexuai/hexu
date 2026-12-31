mod cli;
mod computer_use;
mod crash;
mod daemon;
mod events;
mod files;
mod install;
mod migrate;
mod plugins;
mod service;
mod settings;
mod ssh;
mod status;
mod term;
mod updates;
mod versions;
mod ws;

use cli::Cli;
use files::{Lock, private, read};
use serde_json::{Value as Json, json};
use std::{
    env, fs,
    io::{self, IsTerminal, Read, Write},
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
    sync::LazyLock,
    thread,
    time::{Duration, Instant},
};
fn glob_match(pattern: &str, value: &str, ignore_case: bool, single_wild: bool) -> bool {
    let norm = |s: &str| -> Vec<char> {
        if ignore_case {
            s.chars().map(|c| c.to_ascii_lowercase()).collect()
        } else {
            s.chars().collect()
        }
    };
    let (p, v) = (norm(pattern), norm(value));
    let (mut pi, mut vi, mut star, mut matched) = (0, 0, None, 0);
    while vi < v.len() {
        if pi < p.len() && ((single_wild && p[pi] == '?') || p[pi] == v[vi]) {
            pi += 1;
            vi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            pi += 1;
            matched = vi;
        } else if let Some(s) = star {
            pi = s + 1;
            matched += 1;
            vi = matched;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}
const VERSION: &str = env!("TP_VERSION");
const EXE: &str = env::consts::EXE_SUFFIX;
type Result<T = ()> = std::result::Result<T, Error>;
#[derive(Debug)]
struct Error {
    kind: &'static str,
    message: String,
    hint: Option<String>,
}
fn error(kind: &'static str, message: impl ToString) -> Error {
    Error {
        kind,
        message: message.to_string(),
        hint: None,
    }
}
fn usage(message: impl ToString) -> Error {
    error("usage", message)
}
impl Error {
    fn hint(mut self, hint: impl ToString) -> Self {
        self.hint = Some(hint.to_string());
        self
    }
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        let err = error("io", &e);
        match e.kind() {
            io::ErrorKind::PermissionDenied => err.hint("check who owns the path"),
            io::ErrorKind::StorageFull => err.hint("free some disk space"),
            _ => err,
        }
    }
}
trait Field {
    fn s(&self, key: &str) -> &str;
    fn arr(&self, key: &str) -> &[Json];
    fn yes(&self, key: &str) -> bool;
}
impl Field for Json {
    fn s(&self, key: &str) -> &str {
        self[key].as_str().unwrap_or_default()
    }
    fn arr(&self, key: &str) -> &[Json] {
        self[key].as_array().map(Vec::as_slice).unwrap_or_default()
    }
    fn yes(&self, key: &str) -> bool {
        self[key] == true
    }
}
fn var(name: &str) -> Option<String> {
    env::var(name).ok().filter(|v| !v.is_empty())
}
fn home() -> PathBuf {
    env::home_dir().unwrap_or_default()
}
fn config_root() -> PathBuf {
    var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
}
fn resolve(p: impl AsRef<Path>) -> PathBuf {
    let mut path = PathBuf::new();
    for part in env::current_dir().unwrap_or_default().join(p).components() {
        match part {
            std::path::Component::ParentDir => {
                path.pop();
            }
            _ => path.push(part),
        }
    }
    path
}
fn expand(p: &str) -> PathBuf {
    if p == "~" {
        home()
    } else if let Some(tail) = p.strip_prefix("~/") {
        home().join(tail)
    } else {
        PathBuf::from(p)
    }
}
fn host() -> String {
    format!(
        "{}-{}",
        if cfg!(target_os = "macos") {
            "darwin"
        } else {
            env::consts::OS
        },
        match env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            other => other,
        }
    )
}
struct Paths {
    prefix: PathBuf,
    opt: PathBuf,
    bin: PathBuf,
    home: PathBuf,
}
impl Paths {
    fn new(arg: Option<&str>) -> Self {
        let prefix = resolve(
            env::var_os("TP_PREFIX")
                .map(PathBuf::from)
                .unwrap_or_else(|| home().join(".local")),
        );
        let dir = resolve(expand(
            arg.or(var("PASEO_HOME").as_deref()).unwrap_or("~/.paseo"),
        ));
        Self {
            opt: prefix.join("opt").join("turbopaseo"),
            bin: prefix.join("bin"),
            prefix,
            home: dir,
        }
    }
    fn lock(&self) -> Result<Lock> {
        Lock::acquire(&self.prefix.join("opt").join(".turbopaseo.lock"), &self.opt)
    }
    fn link(&self, name: &str) -> PathBuf {
        self.bin.join(if cfg!(windows) {
            format!("{name}.cmd")
        } else {
            name.into()
        })
    }
    fn required(&self) -> Result<PathBuf> {
        self.binary()
            .ok_or_else(|| error("not_found", "Paseo is not installed").hint("run: tp install"))
    }
}
fn warn(s: impl std::fmt::Display) {
    eprintln!("tp: {s}")
}
fn run(c: &Cli) -> Result<i32> {
    let p = Paths::new(c.get("home"));
    match c.command.as_str() {
        "version" => cli::write_description(VERSION)?,
        "help" | "schema" => c.describe(&p)?,
        "config list" | "config set" | "config unset" | "config get" => settings::config(c, &p)?,
        "install" | "update" => updates::run(c, &p)?,
        "remove" | "prune" | "rollback" | "releases" => install::manage(c, &p)?,
        "plugins sync" => plugins::command(c, &p)?,
        "doctor" | "status" | "logs" => status::run(c, &p)?,
        "computer-use" => computer_use::command(c)?,
        "service" => service::command(c, &p)?,
        "start" | "stop" | "restart" | "reload" => daemon::run(c, &p)?,
        "pair" => {
            let mut child = Command::new(p.binary().unwrap_or_else(|| "paseo-tp".into()));
            child.arg("pair");
            for name in ["home", "host"] {
                if let Some(v) = c.get(name) {
                    child.arg(format!("--{name}")).arg(v);
                }
            }
            if c.has("relay") {
                child.arg("--relay");
            }
            if c.json {
                child.arg("--json");
            }
            return child.status().map(|s| s.code().unwrap_or(1)).map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    error("not_found", "Paseo is not installed").hint("run: tp install")
                } else {
                    e.into()
                }
            });
        }
        "migrate" => migrate::run(c, &p)?,
        "ssh" => ssh::run(c, &p)?,
        "events" => events::run(c, &p)?,
        s if s.starts_with("term ") => return term::run(c, &p),
        _ => return Err(usage(&c.command)),
    };
    Ok(0)
}
fn main() {
    crash::install();
    #[allow(
        deprecated,
        reason = "Use the same portable ring provider for HTTPS and WebSocket TLS"
    )]
    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("TLS provider already installed");
    let mut cli = Cli::default();
    let mut invalid = None;
    let argv = env::args_os()
        .skip(1)
        .enumerate()
        .map(|(i, arg)| {
            arg.into_string().unwrap_or_else(|_| {
                invalid.get_or_insert(i + 1);
                String::new()
            })
        })
        .collect();
    let parsed = cli.parse(argv);
    let code = match if let Some(n) = invalid {
        Err(usage(format!("argument {n} contains invalid Unicode")))
    } else {
        parsed.and_then(|_| run(&cli))
    } {
        Ok(code) => code,
        Err(e) => cli.report(e),
    };
    process::exit(code)
}
