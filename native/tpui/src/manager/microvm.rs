use super::*;
use crate::microvm::{Job, MicroVmBackend as Backend, Settings, smol};

pub(super) struct Pending {
    id: String,
    workspace: Option<String>,
    settings: Option<Value>,
    job: Job<Value>,
}

#[cfg(test)]
impl Pending {
    pub(super) fn wait_for_test(&self) {
        let _ = self.job.wait();
    }
}

fn settings(cfg: &Settings) -> Value {
    json!({
        "enabled": cfg.enabled, "backend": cfg.backend, "persistent": cfg.persistent, "image": cfg.image,
        "network": if cfg.offline { "offline" } else { "allow" },
        "mount": if cfg.writable { "read-write" } else { "read-only" },
        "cpus": cfg.limits.cpus, "memoryMiB": cfg.limits.memory_mib, "diskGiB": cfg.limits.disk_gib,
    })
}

fn configure(current: &Settings, patch: &Value) -> Result<Settings, &'static str> {
    let fields = patch
        .as_object()
        .filter(|obj| !obj.is_empty())
        .ok_or("Supply settings to change.")?;
    let mut cfg = current.clone();
    for (key, value) in fields {
        let number = || {
            value
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or("Expected an unsigned integer.")
        };
        match key.as_str() {
            "enabled" => cfg.enabled = value.as_bool().ok_or("Expected a boolean for enabled.")?,
            "persistent" => cfg.persistent = value.as_bool().ok_or("Expected a boolean for persistent.")?,
            "backend" => {
                cfg.backend = serde_json::from_value(value.clone()).map_err(|_| "Unknown backend.")?;
                if matches!(
                    cfg.backend,
                    Backend::Custom | Backend::Unknown | Backend::Lima | Backend::Edera
                ) {
                    return Err("Select a built-in launch backend.");
                }
            }
            "image" => {
                cfg.image = value
                    .as_str()
                    .filter(|s| {
                        !s.is_empty()
                            && s.len() <= 1024
                            && !s.starts_with('-')
                            && !s.chars().any(|c| c.is_control() || c.is_whitespace())
                    })
                    .ok_or("Invalid guest image.")?
                    .to_owned();
            }
            "network" => {
                cfg.offline = match value.as_str() {
                    Some("allow") => false,
                    Some("offline") => true,
                    _ => return Err("Choose allow or offline."),
                }
            }
            "mount" => {
                cfg.writable = match value.as_str() {
                    Some("read-only") => false,
                    Some("read-write") => true,
                    _ => return Err("Choose read-only or read-write."),
                }
            }
            "cpus" => cfg.limits.cpus = number()?,
            "memoryMiB" => cfg.limits.memory_mib = number()?,
            "diskGiB" => cfg.limits.disk_gib = number()?,
            _ => return Err("Unknown MicroVM setting."),
        }
    }
    if !cfg.limits.valid() {
        return Err("Use 1 to 16 CPUs, 512 to 32768 MiB memory and 1 to 128 GiB disk.");
    }
    if cfg.persistent && !matches!(cfg.backend, Backend::SmolVm | Backend::Auto) {
        return Err("Persistent mode requires smolVm or auto.");
    }
    if cfg.backend == Backend::Firecracker && cfg.writable
        || matches!(cfg.backend, Backend::Tart | Backend::DockerSandbox) && cfg.offline
    {
        return Err("Backend does not support that workspace or network policy.");
    }
    Ok(cfg)
}

impl AppState {
    pub(super) fn manager_microvm(
        &mut self,
        ctx: &egui::Context,
        action: &str,
        p: &Value,
        id: &str,
    ) -> Result<Value, &'static str> {
        if !self.is_local_host() || !matches!(self.connection, ConnectionState::Connected(_)) {
            return Err("MicroVM actions require a local TPUI connection.");
        }
        if p.get("dryRun").is_some_and(|v| !v.is_boolean())
            || p.get("confirm").is_some_and(|v| !v.is_boolean())
            || p.get("workspaceId")
                .is_some_and(|v| !v.is_string() || action == "configure")
            || p.get("settings").is_some() && action != "configure"
        {
            return Err("Invalid MicroVM parameters.");
        }
        if self.manager.pending_microvm.is_some() || self.microvm.busy() {
            return Err("Another MicroVM request is in progress.");
        }
        if action == "configure" {
            let cfg = configure(&self.config.microvm, &p["settings"])?;
            let data = json!({"settings":settings(&cfg)});
            self.config.microvm = cfg;
            self.config.save();
            crate::ui::ping::trigger_subtle(ctx, "settings.microvm", None);
            return Ok(data);
        }
        let operation = match action {
            "inspect" => smol::Action::Refresh,
            "suspend" => smol::Action::Suspend,
            "resume" => smol::Action::Resume,
            "destroy" => smol::Action::Destroy,
            _ => return Err("Unknown MicroVM action."),
        };
        let inspecting = action == "inspect";
        let workspace = p["workspaceId"].as_str().or_else(|| {
            if inspecting {
                self.selected_workspace_id.as_deref()
            } else {
                None
            }
        });
        let folder = workspace
            .and_then(|id| self.workspaces.get(id))
            .map(|ws| ws.directory())
            .filter(|s| !s.is_empty());
        if !inspecting && (folder.is_none() || !self.config.microvm.enabled) {
            return Err("Enable MicroVMs and specify a local workspaceId.");
        }
        let cfg = &self.config.microvm;
        self.manager.pending_microvm = Some(Pending {
            id: id.to_owned(),
            workspace: workspace.map(str::to_owned),
            settings: inspecting.then(|| settings(cfg)),
            job: smol::manager_job(ctx.clone(), cfg.clone(), folder.map(str::to_owned), operation),
        });
        Ok(Value::Null)
    }

    pub(super) fn finish_manager_microvm(&mut self) {
        let Some(pending) = &self.manager.pending_microvm else {
            return;
        };
        let Some(answer) = pending.job.get() else { return };
        let result = answer.as_ref().map_err(String::as_str).map(|value| {
            let mut data = value.clone();
            if let Some(settings) = &pending.settings {
                data["settings"] = settings.clone();
            }
            data["workspaceId"] = json!(pending.workspace);
            data
        });
        self.surface_reply(&pending.id, result);
        if pending.settings.is_none()
            && !self.microvm.busy()
            && self
                .microvm
                .target
                .as_ref()
                .is_some_and(|(_, ws, _)| Some(ws) == pending.workspace.as_ref())
        {
            self.microvm.confirm_destroy = None;
            self.microvm.session = None;
        }
        self.manager.pending_microvm = None;
    }
}
