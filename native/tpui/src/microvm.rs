//! Local, one-shot agent jobs. No daemon request can express a required VM boundary.

mod firecracker;
mod probe;
mod run;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MicroVmBackend {
    #[default]
    Auto,
    Firecracker,
    Tart,
    DockerSandbox,
    SmolVm,
    AppleContainer,
    Libkrun,
    Edera,
    Lima,
    Custom,
    #[serde(other)]
    Unknown,
}

use MicroVmBackend::*;

impl MicroVmBackend {
    pub const ALL: [Self; 10] = [
        Auto,
        Firecracker,
        Tart,
        DockerSandbox,
        SmolVm,
        AppleContainer,
        Libkrun,
        Edera,
        Lima,
        Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Auto => "Auto",
            Firecracker => "Firecracker",
            Tart => "Tart",
            DockerSandbox => "Docker Sandboxes",
            SmolVm => "smolvm",
            AppleContainer => "Apple container",
            Libkrun => "libkrun (Podman)",
            Edera => "Edera",
            Lima => "Lima",
            Custom => "Custom",
            Unknown => "Unsupported backend",
        }
    }

    pub fn suspend(self) -> &'static str {
        match self {
            Firecracker => "RAM snapshots via the Firecracker API",
            Tart => "RAM suspend with compatible guests (Linux from Tart 2.42)",
            SmolVm => "RAM pause and resume on branchable machines",
            DockerSandbox => "Local stop keeps files only",
            Edera => "Zone suspend and version-dependent RAM export",
            Lima => "RAM snapshots only with running, mount-free QEMU guests",
            AppleContainer | Libkrun => "No portable RAM resume",
            _ => "Resume support depends on the launcher",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub enabled: bool,
    pub backend: MicroVmBackend,
    pub writable: bool,
    pub offline: bool,
    pub harness: String,
    pub image: String,
    pub tap: String,
    pub custom: String,
    pub extra_args: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            backend: Auto,
            writable: false,
            offline: false,
            harness: r#"["opencode","run","--"]"#.into(),
            image: String::new(),
            tap: String::new(),
            custom: String::new(),
            extra_args: "[]".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runtime {
    pub backend: MicroVmBackend,
    program: PathBuf,
    // Guest bundle for Firecracker, OCI runtime for Podman.
    resource: Option<PathBuf>,
}

impl Runtime {
    pub fn policy(&self, settings: &Settings) -> Result<(), &'static str> {
        match self.backend {
            Firecracker if settings.writable => Err("Firecracker needs an isolated copy. Choose Protect host."),
            Tart | DockerSandbox if settings.offline => {
                Err("Offline is unavailable here. Choose a backend with network isolation.")
            }
            Custom if self.program != std::path::Path::new(&settings.custom) => {
                Err("Check the new launcher path again.")
            }
            _ => Ok(()),
        }
    }
}

#[derive(Default)]
pub struct Report(Vec<(MicroVmBackend, Result<Runtime, &'static str>)>);

impl Report {
    pub fn resolve(&self, choice: MicroVmBackend, settings: &Settings) -> Result<&Runtime, &'static str> {
        if choice == Auto {
            return self
                .0
                .iter()
                .filter_map(|(_, result)| result.as_ref().ok())
                .find(|rt| rt.backend != Custom && rt.policy(settings).is_ok())
                .ok_or("No compatible runtime. Select a backend for setup instructions.");
        }
        let runtime = self
            .0
            .iter()
            .find(|(backend, _)| *backend == choice)
            .ok_or("Choose a supported backend.")?
            .1
            .as_ref()
            .map_err(|e| *e)?;
        runtime.policy(settings)?;
        Ok(runtime)
    }
}

pub type Job<T> = Arc<OnceLock<Result<T, String>>>;

fn worker<T: Send + Sync + 'static>(
    ctx: egui::Context,
    task: impl FnOnce(tokio::runtime::Runtime) -> Result<T, String> + Send + 'static,
) -> Job<T> {
    let job = Job::default();
    let result = job.clone();
    if let Err(error) = std::thread::Builder::new().name("tpui-microvm".into()).spawn(move || {
        let answer = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())
            .and_then(task);
        let _ = result.set(answer);
        ctx.request_repaint();
    }) {
        let _ = job.set(Err(error.to_string()));
    }
    job
}

pub fn check(ctx: egui::Context, custom: String) -> Job<Report> {
    if cfg!(test) {
        return Arc::new(OnceLock::from(Ok(Report::default())));
    }
    worker(ctx, move |rt| Ok(probe::local(&rt, &custom)))
}

pub fn launch(ctx: egui::Context, runtime: Runtime, settings: Settings, folder: String, prompt: String) -> Job<String> {
    if cfg!(test) || !settings.enabled {
        return Arc::new(OnceLock::from(Err("VM launch is disabled.".into())));
    }
    worker(ctx, move |rt| {
        rt.block_on(run::launch(runtime, settings, folder, prompt))
    })
}

#[derive(Default)]
pub struct Panel {
    pub target: Option<(String, String, String)>,
    pub prompt: String,
    pub result: Option<(MicroVmBackend, Job<String>)>,
}
