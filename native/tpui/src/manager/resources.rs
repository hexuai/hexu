use super::*;
use crate::ask::DatabaseCompactMode;
use crate::processes::{Owner, ProcessInfo, qos::Priority};
use crate::ui::widgets::{ButtonKind, TextButton, confirm_dialog};

const PAGE: usize = 50;

#[derive(Default)]
pub(crate) struct Resources {
    until: Option<Instant>,
    pending: Option<Removal>,
    job: Option<crossbeam_channel::Receiver<Result<String, String>>>,
    outcome: Option<String>,
}

impl Resources {
    pub(crate) fn sampling(&self) -> bool {
        self.until.is_some_and(|deadline| Instant::now() < deadline)
    }

    pub(crate) fn confirming(&self) -> bool {
        self.pending.is_some()
    }
}

enum Removal {
    Stop { name: String, targets: Vec<(u32, u64)> },
    File(crate::scratch::Entry),
}

impl Removal {
    /// Returns what was done.
    fn run(self) -> Result<String, String> {
        match self {
            Self::Stop { name, targets } => {
                for (pid, started) in targets.into_iter().rev() {
                    crate::processes::terminate(pid, started).map_err(|err| format!("PID {pid}: {err}"))?;
                }
                Ok(format!("Stopped {name}"))
            }
            Self::File(entry) => {
                let path = std::path::Path::new(&entry.path);
                let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
                let born = crate::scratch::unix_secs(meta.created())
                    .or_else(|| crate::scratch::unix_secs(meta.modified()));
                if !meta.is_file()
                    || born != Some(entry.born)
                    || path.canonicalize().ok().as_deref() != Some(path)
                    || crate::scratch::own_use(&meta).map(|(bytes, _)| bytes) != entry.bytes
                {
                    return Err("Scratch file changed. Refresh Resources.".into());
                }
                std::fs::remove_file(path).map_err(|err| err.to_string())?;
                Ok(format!("Deleted {}", crate::display::home_relative(path)))
            }
        }
    }
}

impl AppState {
    fn protected_process(&self, process: &ProcessInfo) -> bool {
        if process.pid <= 1 || process.pid == std::process::id() || process.started == 0 {
            return true;
        }
        match &process.owner {
            Owner::Paseo => true,
            Owner::Agent { id, .. } => self.is_manager_agent_id(id),
            Owner::Terminal { .. } | Owner::Script { .. } => false,
        }
    }

    fn stop_targets(&self, pid: u32, started: u64) -> Result<Removal, &'static str> {
        if self.manager.agent_id.is_none() {
            return Err("Manager identity unavailable.");
        }
        let tree = self.processes.snapshot.tree(pid);
        let root = tree
            .first()
            .filter(|p| p.started == started)
            .ok_or("Process changed. Inspect again.")?;
        if tree.iter().any(|p| self.protected_process(p)) {
            return Err("Cannot stop Manager, TPUI, a daemon or their parent processes.");
        }
        Ok(Removal::Stop {
            name: root.name.clone(),
            targets: tree.iter().map(|p| (p.pid, p.started)).collect(),
        })
    }

    fn cleanable(&self, entry: &crate::scratch::Entry) -> bool {
        #[cfg(windows)]
        let path = entry.path.replace('\\', "/");
        #[cfg(not(windows))]
        let path = &entry.path;
        !entry.is_dir
            && entry.root.is_none()
            && entry.born > 0
            && entry.bytes.is_some()
            && crate::scratch::can_be_entry(path.as_str())
            && (path.contains("/.scratch/") || entry.link.is_some())
            && !path.contains("/.cache/")
            && !entry
                .link
                .as_ref()
                .is_some_and(|link| self.is_manager_agent_id(&link.agent))
            && !self
                .processes
                .snapshot
                .processes
                .iter()
                .any(|p| p.open_scratch_paths.contains(&entry.path))
    }

    fn scratch_target(&self, path: &str, born: i64) -> Result<Removal, &'static str> {
        self.scratch
            .listing()
            .and_then(|listing| listing.entries.iter().find(|e| e.path == path && e.born == born))
            .filter(|e| self.cleanable(e))
            .cloned()
            .map(Removal::File)
            .ok_or("Select a listed, unused scratch file with its current born value.")
    }

    pub(crate) fn confirm_manager_resource_action(&mut self, ctx: &egui::Context) {
        let Some(removal) = &self.manager.resources.pending else {
            return;
        };
        let (title, label, detail) = match removal {
            Removal::Stop { name, targets } => (
                "Stop this process tree?",
                "Stop",
                format!(
                    "Manager requests stopping {name} (PID {}) and {} descendants.",
                    targets[0].0,
                    targets.len() - 1
                ),
            ),
            Removal::File(file) => ("Delete this scratch file?", "Delete", file.path.clone()),
        };
        let Some(answer) = confirm_dialog(
            ctx,
            &self.palette,
            "manager_resource_confirm",
            440.,
            title,
            |ui| {
                ui.label(detail);
            },
            TextButton::new(ButtonKind::Danger, label),
        ) else {
            return;
        };
        let removal = self.manager.resources.pending.take().unwrap();
        self.changes.everything();
        if !answer {
            self.manager.resources.outcome = Some("Cancelled".into());
            return;
        }
        let valid = self.sees_processes()
            && matches!(self.connection, ConnectionState::Connected(_))
            && match &removal {
                Removal::Stop { targets, .. } => matches!(self.stop_targets(targets[0].0, targets[0].1),
                    Ok(Removal::Stop { targets: fresh, .. }) if *targets == fresh),
                Removal::File(file) => {
                    matches!(self.scratch_target(&file.path, file.born), Ok(Removal::File(fresh)) if fresh == *file)
                }
            };
        if !valid {
            self.manager.resources.outcome = Some("Target changed".into());
            self.show_toast(Toast::warning("Nothing changed").detail("What the Manager chose is no longer the same"));
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let ctx = ctx.clone();
        let job = std::thread::Builder::new()
            .name("manager-resources".into())
            .spawn(move || {
                let _ = tx.send(removal.run());
                ctx.request_repaint();
            });
        match job {
            Ok(_) => self.manager.resources.job = Some(rx),
            Err(error) => {
                self.manager.resources.outcome = Some(error.to_string());
                self.show_toast(Toast::failed("Nothing changed").detail(error));
            }
        }
    }

    pub(super) fn poll_manager_resources(&mut self, ctx: &egui::Context) {
        if let Some(job) = &self.manager.resources.job
            && let Ok(result) = job.try_recv()
        {
            self.manager.resources.job = None;
            self.manager.resources.outcome = Some(match &result {
                Ok(_) => "Resources request completed".into(),
                Err(err) => format!("Resources: {err}"),
            });
            self.show_toast(match result {
                Ok(done) => Toast::done(done),
                Err(err) => Toast::failed("The Manager could not do this").detail(err),
            });
            self.scratch.refresh();
            self.refresh_resources(ctx);
        }
    }

    pub(super) fn manager_resources(
        &mut self,
        ctx: &egui::Context,
        action: &str,
        p: &Value,
    ) -> Result<Value, &'static str> {
        if !matches!(self.connection, ConnectionState::Connected(_)) {
            return Err("Daemon disconnected.");
        }
        if matches!(action, "summary" | "inspect" | "refresh") {
            let refresh = action == "refresh";
            self.manager.resources.until = Some(Instant::now() + Duration::from_secs(8));
            if refresh {
                self.refresh_resources(ctx);
                if self.sees_processes() {
                    self.scratch.refresh();
                }
            }
            let database = if cfg!(test) {
                json!({})
            } else {
                crate::ui::processes::ProcessPage::manager_database(self, ctx, refresh)
            };
            if refresh {
                return Ok(json!({"refreshRequested":true}));
            }
            let offset = p["offset"].as_u64().unwrap_or_default() as usize;
            return Ok(self.resource_summary(offset, database));
        }
        if action == "compact_database" {
            if self.daemon_db_compact.in_flight {
                return Err("Database compaction already running.");
            }
            if !self.features().database_compaction {
                return Err("Daemon does not support database compaction.");
            }
            let mode = match p["mode"].as_str() {
                Some("checkpoint") => DatabaseCompactMode::Checkpoint,
                Some("vacuum") => DatabaseCompactMode::Vacuum,
                _ => return Err("Choose checkpoint or vacuum."),
            };
            self.request_daemon_db_compact(mode);
            return Ok(json!({"requested":mode.as_str()}));
        }
        if action == "qos_log" {
            use crate::processes::qos;
            if !self.resource_qos_available() {
                return Err("QoS needs a supported local host.");
            }
            let outcome = p.get("outcome").map(|value| serde_json::from_value::<qos::DecisionKind>(value.clone()))
                .transpose().map_err(|_| "Unknown QoS outcome.")?;
            let limit = p["limit"].as_u64().unwrap_or(15).clamp(1, 50) as usize;
            let report = &self.processes.qos;
            let recent: Vec<_> = report.recent.iter()
                .filter(|event| outcome.is_none_or(|kind| event.kind == kind))
                .take(limit)
                .collect();
            return Ok(json!({
                "enabled": self.config.auto_optimize,
                "pressure": report.headroom,
                "policy": qos::policy_facts().into_iter().collect::<std::collections::BTreeMap<_, _>>(),
                "throttledCount": report.throttled.len(),
                "throttled": report.throttled.iter().take(limit).collect::<Vec<_>>(),
                "error": report.error,
                "decisions": recent
            }));
        }
        if matches!(action, "set_auto_optimize" | "set_agent_priority" | "qos_restore") {
            if !self.config.experimental_resource_qos {
                return Err("Turn on Auto-optimize in Settings > Experimental first.");
            }
            if !self.resource_qos_available() {
                return Err("Auto-optimize needs a supported local host.");
            }
        }
        if !self.sees_processes() {
            return Err("This control needs a local daemon.");
        }
        match action {
            "set_auto_optimize" => {
                let enabled = p["enabled"].as_bool().ok_or("Supply enabled.")?;
                self.set_auto_optimize(enabled, ctx);
                Ok(json!({"autoOptimize":enabled}))
            }
            "qos_restore" => {
                let id = p["agentId"].as_str().filter(|id| {
                    self.agents.contains_key(*id) && self.processes.qos.throttled.contains(*id)
                }).ok_or("Agent is no longer throttled.")?;
                if !self.config.auto_optimize || self.config.agent_priorities.get(id) == Some(&Priority::High) {
                    return Err("Restore is unavailable or already requested.");
                }
                self.set_agent_priority(id.into(), Priority::High, ctx);
                Ok(json!({"agentId":id,"priority":"high","restoreRequested":true}))
            }
            "set_agent_priority" => {
                let id = p["agentId"]
                    .as_str()
                    .filter(|id| self.agents.contains_key(*id))
                    .ok_or("Unknown agent.")?;
                let priority: Priority =
                    serde_json::from_value(p["priority"].clone()).map_err(|_| "Invalid priority.")?;
                self.set_agent_priority(id.into(), priority, ctx);
                Ok(json!({"agentId":id,"priority":priority,"autoOptimize":self.config.auto_optimize}))
            }
            "set_cpu_limit" => {
                let percent = match p.get("percent") {
                    Some(Value::Null) => None,
                    Some(value) if value.as_u64().is_some_and(|n| (1..=100).contains(&n)) => {
                        Some(value.as_u64().unwrap() as u32)
                    }
                    _ => return Err("Supply percent from 1 to 100, or null for no CPU limit."),
                };
                let group = self
                    .cpu_limit()
                    .and_then(|l| l.group.clone())
                    .ok_or("No controllable daemon CPU group.")?;
                self.processes
                    .limiter
                    .set(group, percent, self.processes.snapshot.cores, ctx);
                self.processes
                    .limiter
                    .pending()
                    .ok_or("Could not start CPU limit worker.")?;
                Ok(json!({"requestedPercent":percent}))
            }
            #[cfg(target_os = "linux")]
            "set_disk_limit" => {
                use crate::io_throttle::{IoThrottleMode as Mode, ThrottleLevel as Level};
                let mode = match p["diskMode"].as_str() {
                    Some("off") => Mode::Off,
                    Some("auto") => Mode::Auto,
                    Some("gentle") => Mode::Manual(Level::Elevated),
                    Some("heavy") => Mode::Manual(Level::Heavy),
                    Some("strict") => Mode::Manual(Level::Severe),
                    _ => return Err("Invalid disk mode."),
                };
                let group = self.cpu_limit().and_then(|l| l.group.clone());
                self.processes
                    .io_throttler
                    .set_mode(mode, group, &self.fs_stats.snapshot, ctx)
                    .map_err(|_| "Cannot change disk limit for this daemon.")?;
                Ok(json!({"requestedDiskMode":p["diskMode"]}))
            }
            #[cfg(not(target_os = "linux"))]
            "set_disk_limit" => Err("Disk limits require Linux."),
            "stop_process" | "clean_scratch" => {
                if crate::host::is_flatpak() {
                    return Err("Host removal is unavailable in Flatpak.");
                }
                if self.manager.resources.pending.is_some() || self.manager.resources.job.is_some() {
                    return Err("Finish the current Resources request first.");
                }
                let removal = if action == "stop_process" {
                    let pid = p["pid"]
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or("Invalid PID.")?;
                    let started = p["started"]
                        .as_str()
                        .and_then(|s| s.parse().ok())
                        .ok_or("Supply the process start identity.")?;
                    self.stop_targets(pid, started)?
                } else {
                    self.scratch_target(
                        p["path"].as_str().ok_or("Missing path.")?,
                        p["born"].as_i64().ok_or("Missing born.")?,
                    )?
                };
                self.manager.resources.pending = Some(removal);
                self.manager.resources.outcome = None;
                Ok(json!({"awaitingWindowConfirmation":true}))
            }
            _ => Err("Unknown Resources action."),
        }
    }

    fn resource_summary(&self, offset: usize, database: Value) -> Value {
        let snapshot = &self.processes.snapshot;
        let local = self.sees_processes();
        let mut agents: Vec<_> = self.agents.keys().collect();
        agents.sort_unstable();
        let agent_count = agents.len();
        let agents: Vec<_> = agents
            .into_iter()
            .skip(offset)
            .take(PAGE)
            .map(|id| {
                json!({
                    "agentId":id, "title": self.agents[id].snapshot.display_title(),
                    "status":format!("{:?}",self.agent_status(id)),
                    "priority":self.config.agent_priorities.get(id).copied().unwrap_or_default(),
                    "focused":self.selected_agent_id.as_ref() == Some(id),
                })
            })
            .collect();
        let rows = &snapshot.processes;
        let processes: Vec<_> = rows
            .iter()
            .skip(offset)
            .take(PAGE)
            .map(|p| {
                json!({
                    "pid":p.pid,"started":p.started.to_string(),"parent":p.parent,"name":p.name,
                    "agentId":self.agent_of(&p.owner),"protected":self.protected_process(p),
                    "cpu":p.cpu,"memory":p.memory,"disk":p.disk,"network":p.net,
                    "gpu":p.gpu,"vram":p.vram,"ports":p.listening_ports,
                })
            })
            .collect();
        let listing = self.scratch.listing().filter(|_| local);
        let scratch: Vec<_> = listing.into_iter().flat_map(|l| &l.entries).skip(offset).take(PAGE).map(|e| json!({
            "path":e.path,"directory":e.is_dir,"bytes":e.bytes,"born":e.born,"cleanable":self.cleanable(e),
        })).collect();
        let disk = snapshot
            .space
            .map(|s| json!({"total":s.total,"used":s.total.saturating_sub(s.free),"free":s.free}));
        #[cfg(target_os = "linux")]
        let disk_limit = local.then(|| {
            use crate::io_throttle::IoThrottleMode;
            let control = &self.processes.io_throttler;
            let mode = match control.mode {
                IoThrottleMode::Off => "off".into(),
                IoThrottleMode::Auto => "auto".into(),
                IoThrottleMode::Manual(level) => level.label().to_ascii_lowercase(),
            };
            json!({"mode":mode,"cap":control.level.cap_summary(),"pending":control.pending})
        });
        #[cfg(not(target_os = "linux"))]
        let disk_limit = Value::Null;
        let limits = self.cpu_limit();
        json!({
            "local":local, "loading":snapshot.cores == 0,"offset":offset,"pageSize":PAGE,
            "cpu":rows.iter().map(|p| p.cpu).sum::<f32>(),"cores":snapshot.cores,
            "memory":rows.iter().map(|p| p.memory).sum::<u64>(),"totalMemory":snapshot.total_memory,
            "disk":disk,"diskActivity":rows.iter().map(|p| p.disk).sum::<crate::processes::DiskUse>(),
            "gpu":crate::gpu::summary_utilization(&snapshot.gpus),"gpus":snapshot.gpus,
            "vram":crate::gpu::summary_vram(&snapshot.gpus).map(|(used,total)|json!({"used":used,"total":total})),
            "network":snapshot.has_net_io.then(|| rows.iter().map(|p| p.net).sum::<crate::processes::NetUse>()),
            "database":database,"compacting":self.daemon_db_compact.in_flight,
            "processes":processes,"processCount":rows.len(),"agents":agents,"agentCount":agent_count,
            "cpuLimitCores":limits.and_then(|l| l.cores),"cpuLimitPending":self.processes.limiter.pending().is_some(),
            "canSetLimits":local && limits.is_some_and(|l| l.group.is_some()),"diskLimit":disk_limit,
            "experimentalResourceQos":self.config.experimental_resource_qos,"autoOptimize":self.config.auto_optimize,
            "qosAvailable":self.resource_qos_available(),"qos":{
                "throttledCount":self.processes.qos.throttled.len(),
                "decisionCount":self.processes.qos.recent.len(),
                "headroom":self.processes.qos.headroom,
                "error":self.processes.qos.error
            },
            "scratch":scratch,"scratchCount":listing.map(|l| l.entries.len()),
            "suggestions":crate::ui::suggestions::manager_suggestions(self),
            "awaitingWindowConfirmation":self.manager.resources.confirming(),"outcome":self.manager.resources.outcome,
        })
    }
}
