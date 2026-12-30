use super::PLUGIN;
use crate::ask::Ask;
use crate::client::UiCommand;
use crate::plugins::PluginListItem;
use crate::state::{AppState, ConnectionState};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::io;
use std::path::Path;

const FILES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/manager.rs"));
const MARKER: &str = ".turbopaseo-bundled";

#[derive(Debug, PartialEq)]
pub(crate) enum Action {
    Skip,
    Install { path: String, enable_plugins: bool },
    Reload(String),
}

impl AppState {
    fn listed_manager(&self) -> Option<&PluginListItem> {
        self.plugins.iter().find(|p| p.id == PLUGIN)
    }

    fn manager_missing(&self) -> bool {
        matches!(&self.connection, ConnectionState::Connected(info)
            if !self.config.manager_seen_on.contains(&info.server_id))
            && self.listed_manager().is_none()
    }

    pub(crate) fn check_manager_bundle(&mut self, ctx: &egui::Context) {
        let ConnectionState::Connected(info) = &self.connection else {
            return;
        };
        let url = self.daemon_url.trim();
        if !(crate::local_diff::is_local_daemon(url)
            || url.starts_with("tp3+unix://")
            || url.starts_with("tp3+shm://"))
            || info.server_id.is_empty()
            || !self.features().plugin_source_installation
            || semver::Version::parse(info.version.trim_start_matches('v'))
                .is_ok_and(|v| (v.major, v.minor) < (0, 23))
        {
            return;
        }
        // Remember a successful listing so removals through other clients also survive a restart.
        if self.listed_manager().is_some() && self.config.manager_seen_on.insert(info.server_id.clone()) {
            self.config.save();
        }
        if self.plugins_listed {
            return;
        }
        let installed = match self.listed_manager() {
            Some(p)
                if p.is_running(PLUGIN)
                    && p.required != Some(true)
                    && Path::new(&p.path).ends_with(Path::new(".tpui").join(PLUGIN))
                    && p.source.as_deref().is_none_or(|s| s == "directory")
                    && p.installation
                        .as_ref()
                        .is_none_or(|i| i.identity.kind == "directory") =>
            {
                Some(p.path.clone())
            }
            None if self.manager_missing() => None,
            _ => return,
        };
        #[cfg(test)]
        let Some(home) = self.manager.bundle_home.clone() else {
            return;
        };
        let server = info.server_id.clone();
        let ctx = ctx.clone();
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.manager.bundle = Some(rx);
        std::thread::spawn(move || {
            #[cfg(not(test))]
            let Some(home) = crate::places::paseo_home() else {
                return;
            };
            let result = prepare(&home, &server, installed.as_deref());
            if tx.send(result).is_ok() {
                ctx.request_repaint();
            }
        });
    }

    pub(crate) fn poll_manager_bundle(&mut self) -> bool {
        let Some(rx) = &self.manager.bundle else {
            return false;
        };
        let result = match rx.try_recv() {
            Err(crossbeam_channel::TryRecvError::Empty) => return false,
            Err(_) => Ok(Action::Skip),
            Ok(result) => result,
        };
        self.manager.bundle = None;
        match result {
            Ok(Action::Install { path, enable_plugins }) if self.manager_missing() => {
                if enable_plugins {
                    if self.plugins.iter().any(|p| p.enabled) {
                        return false;
                    }
                    self.ask(Ask::EnablePluginsForManager(path));
                } else {
                    self.install_missing_manager(path);
                }
            }
            Ok(Action::Reload(path))
                if self
                    .listed_manager()
                    .is_some_and(|p| p.is_running(PLUGIN) && p.path == path && p.required != Some(true)) =>
            {
                self.send_cmd(UiCommand::PluginReload {
                    plugin_id: PLUGIN.into(),
                });
            }
            Err(error) => self.show_toast(format!("Could not prepare Manager. {error}")),
            _ => return false,
        }
        true
    }

    pub(crate) fn install_missing_manager(&self, path: String) {
        // Directory installation atomically registers the ID as enabled and starts it.
        if self.manager_missing() {
            self.ask(Ask::InstallManager(path));
        }
    }
}

fn read_json(path: &Path) -> io::Result<Value> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(serde_json::from_str(text.trim_start_matches('\u{feff}'))?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(e),
    }
}

fn prepare(home: &Path, server: &str, installed: Option<&str>) -> io::Result<Action> {
    // A loopback port can forward to another daemon.
    let home = std::path::absolute(home)?;
    if !fs::read_to_string(home.join("server-id")).is_ok_and(|id| id.trim() == server) {
        return Ok(Action::Skip);
    }
    let config = read_json(&home.join("config.json"))?;
    let plugins = home.join("plugins");
    // A top-level marker would tell tp that a Standard Paseo home has already migrated.
    let root = plugins.join(".tpui");
    let target = root.join(PLUGIN);
    let path = target.to_str().ok_or(io::ErrorKind::InvalidData)?.to_owned();
    let configured = &config["plugins"][PLUGIN];
    let enable_plugins = match config.get("pluginsEnabled") {
        Some(Value::Bool(true)) => false,
        None if config["plugins"]
            .as_object()
            .is_none_or(|p| p.values().all(|v| v["enabled"] == false)) =>
        {
            true
        }
        _ => return Ok(Action::Skip),
    };
    if !config.is_object() || read_json(&plugins.join("sources.json"))?.get(PLUGIN).is_some() {
        return Ok(Action::Skip);
    }
    if let Some(listed) = installed {
        if Path::new(listed) != target
            || configured["path"] != listed
            || configured["enabled"] == false
            || configured["source"] != "directory"
        {
            return Ok(Action::Skip);
        }
    } else if !configured.is_null()
        || plugins.join(PLUGIN).try_exists()?
        || read_json(&plugins.join(".turbopaseo-seeded.json"))?["seeded"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|id| id == PLUGIN))
    {
        return Ok(Action::Skip);
    }
    for dir in [&plugins, &root] {
        match fs::create_dir(dir) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && fs::symlink_metadata(dir)?.is_dir() => {}
            Err(e) => return Err(e),
        }
    }
    let _lock = crate::session::lock_private(&root, "manager.lock")?;
    publish(
        &root,
        &target,
        installed,
        Action::Install { path, enable_plugins },
    )
}

fn publish(root: &Path, target: &Path, installed: Option<&str>, install: Action) -> io::Result<Action> {
    let tag = crate::releases::release_tag().unwrap_or(concat!("tpui-v", env!("CARGO_PKG_VERSION")));
    let previous = match fs::symlink_metadata(target) {
        Ok(meta) if meta.is_dir() => {
            let marker = read_json(&target.join(MARKER))?;
            if marker["owner"] != "tpui" || marker["id"] != PLUGIN || marker["version"] != 1 {
                return Ok(Action::Skip);
            }
            let Some(old) = marker["tag"].as_str() else {
                return Ok(Action::Skip);
            };
            if installed.is_some() && !crate::releases::is_newer(tag, old) {
                return Ok(Action::Skip);
            }
            if crate::releases::is_newer(old, tag) || !marker["digest"].is_string() {
                return Ok(Action::Skip);
            }
            Some(marker)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound && installed.is_none() => None,
        _ => return Ok(Action::Skip),
    };
    let stage = root.join(format!(".stage-{}", crate::host::instance()));
    fs::create_dir(&stage)?;
    let result = (|| {
        for &(file, bytes) in FILES {
            let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
            crate::session::write_private(&stage.join(dir), name, bytes)?;
        }
        let hash = digest(&stage)?;
        let marker = json!({"owner":"tpui","id":PLUGIN,"version":1,"tag":tag,"digest":hash});
        let bytes = marker.to_string();
        crate::session::write_private(&stage, MARKER, bytes.as_bytes())?;
        if let Some(old) = previous {
            if old["digest"] != digest(target)? {
                return Ok(Action::Skip);
            }
            if old["digest"] == hash {
                if old["tag"] != tag {
                    crate::session::write_private(target, MARKER, bytes.as_bytes())?;
                }
                return Ok(if installed.is_some() {
                    Action::Skip
                } else {
                    install
                });
            }
            replace(target, &stage)?;
        } else {
            fs::rename(&stage, target)?;
        }
        Ok(match installed {
            None => install,
            Some(listed) => Action::Reload(listed.into()),
        })
    })();
    let _ = fs::remove_dir_all(&stage);
    result
}

fn replace(target: &Path, stage: &Path) -> io::Result<()> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    return crate::skills::exchange(target, stage);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let backup = stage.with_extension("old");
        fs::rename(target, &backup)?;
        if let Err(e) = fs::rename(stage, target) {
            fs::rename(backup, target)?;
            return Err(e);
        }
        fs::remove_dir_all(backup)
    }
}

pub(crate) fn digest(root: &Path) -> io::Result<String> {
    fn visit(dir: &Path, prefix: &str, hash: &mut Sha256) -> io::Result<()> {
        let mut entries = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| io::ErrorKind::InvalidData)?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                hash.update(format!("D:{prefix}{name}\0"));
                visit(&entry.path(), &format!("{prefix}{name}/"), hash)?;
            } else if !kind.is_file() {
                return Err(io::ErrorKind::InvalidData.into());
            } else if !prefix.is_empty() || name != MARKER {
                hash.update(format!("F:{prefix}{name}\0"));
                let mut file = fs::File::open(entry.path())?;
                let mut contents = Sha256::new();
                let mut buffer = [0u8; 8192];
                loop {
                    let count = io::Read::read(&mut file, &mut buffer)?;
                    if count == 0 {
                        break;
                    }
                    contents.update(&buffer[..count]);
                }
                hash.update(contents.finalize());
            }
        }
        Ok(())
    }
    let mut hash = Sha256::new();
    visit(root, "", &mut hash)?;
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests;
