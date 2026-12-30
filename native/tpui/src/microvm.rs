//! Local agent jobs. No daemon request can express a required VM boundary.

mod firecracker;
mod probe;
mod run;
pub mod smol;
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
        SmolVm,
        Firecracker,
        Tart,
        DockerSandbox,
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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub enabled: bool,
    pub backend: MicroVmBackend,
    pub persistent: bool,
    pub limits: smol::Limits,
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
            persistent: false,
            limits: smol::Limits::default(),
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
    pub smol: smol::Support,
    // Guest bundle for Firecracker, OCI runtime for Podman.
    resource: Option<PathBuf>,
}

impl Runtime {
    pub fn policy(&self, settings: &Settings) -> Result<(), &'static str> {
        match self.backend {
            SmolVm if !settings.limits.valid() => Err("Invalid smolvm resource limits."),
            SmolVm if !settings.offline && !self.smol.allow => {
                Err("Update smolvm for --block-private or choose Offline.")
            }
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
    #[cfg(test)]
    pub fn of_custom(program: &str) -> Self {
        let runtime = Runtime { backend: Custom, program: program.into(), smol: Default::default(), resource: None };
        Self(vec![(Custom, Ok(runtime))])
    }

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
        // New agent and Experimental settings draw outside the retained panes.
        crate::pane::wake_for_events(&ctx);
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
    /// Whether the task field takes the focus once it is drawn.
    pub starts_typing: bool,
    pub result: Option<(MicroVmBackend, Job<String>)>,
    pub persistent: bool,
    /// The last question to the machine of the workspace.
    pub session: Option<Job<smol::Session>>,
    /// What that question does, for the reader.
    pub doing: &'static str,
    /// Whether its answer has been taken.
    pub settled: bool,
    /// The last answer that tells about the machine.
    pub machine: Option<Job<smol::Session>>,
    /// What the last task of the machine printed, or why an action failed.
    pub output: Option<Result<String, String>>,
    pub confirm_destroy: Option<String>,
}

impl Panel {
    pub fn busy(&self) -> bool {
        self.result.as_ref().is_some_and(|(_, job)| job.get().is_none())
            || self.session.as_ref().is_some_and(|job| job.get().is_none())
    }
}
