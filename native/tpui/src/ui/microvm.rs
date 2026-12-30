use super::detail_render::code_well_frame;
use super::plugins::PAGE_WIDTH;
use super::settings::{
    SettingsAction, field_label, row_rule, section_gap, section_heading, setting_row, slider_row, status_row_with,
};
use super::widgets::{
    ButtonKind, CONTROL_HEIGHT, FieldStyle, IconButton, MenuRow, SelectStyle, TextButton, Tone, badge, busy_button, card,
    confirm_dialog, copy_button, fact_row, fold_row, growing_field_with_id, loading_mark, loading_row, menu_row, muted, notice,
    page, page_header, segmented_control, select, text_field,
};
use crate::display::home_relative;
use crate::icons::Icon;
use crate::microvm::smol::{self, Action, Status};
use crate::microvm::{self, Job, MicroVmBackend as Backend, Panel, Report, Runtime, Settings};
use crate::state::{ActiveView, AppState, ConnectionState};
use crate::theme::{Palette, ui_mono, ui_row};
use egui::{Align, Id, Layout, RichText, Ui};
use std::path::Path;

const GUIDE: &str = "https://github.com/maci0/turbopaseo/blob/main/docs/research/agent-microvms.md";

fn inventory_id() -> Id {
    Id::unique("microvm/inventory")
}

fn inventory(ui: &Ui, cfg: &Settings, refresh: bool) -> Job<Report> {
    let id = inventory_id();
    if !refresh && let Some(job) = ui.data(|d| d.get_temp(id)) {
        return job;
    }
    let job = microvm::check(ui.ctx().clone(), cfg.custom.clone());
    ui.data_mut(|d| d.insert_temp(id, job.clone()));
    job
}

fn resolve<'a>(job: &'a Job<Report>, cfg: &Settings, backend: Backend) -> Result<&'a Runtime, &'a str> {
    job.get()
        .ok_or("Checking local runtimes")?
        .as_ref()
        .map_err(String::as_str)?
        .resolve(backend, cfg)
}

fn limits(ui: &mut Ui, p: &Palette, limits: &mut smol::Limits) -> bool {
    use smol::Limits;
    let default = Limits::default();
    let mut changed = false;
    // Memory is kept in MiB and shown in GB. `size` is how much of the kept unit one of the shown makes.
    for (title, description, field, range, reset, size, step, unit) in [
        ("CPUs", "Processors that a new machine may use.", &mut limits.cpus, Limits::CPUS, default.cpus, 1.0, 1.0, ""),
        ("Memory", "Memory that a new machine may use.", &mut limits.memory_mib, Limits::MEMORY, default.memory_mib, 1024.0, 0.5, " GB"),
        ("Disk", "Room for the image and the files of a new machine.", &mut limits.disk_gib, Limits::DISK, default.disk_gib, 1.0, 1.0, " GB"),
    ] {
        row_rule(ui, p);
        let shown = |value: u32| value as f32 / size;
        let mut value = shown(*field);
        let range = shown(*range.start())..=shown(*range.end());
        if slider_row(ui, p, (title, description), &mut value, range, shown(reset), (step, unit)) {
            *field = (value * size) as u32;
            changed = true;
        }
    }
    changed
}

pub(super) fn settings(ui: &mut Ui, p: &Palette, cfg: &mut Settings, action: &mut SettingsAction) {
    row_rule(ui, p);
    let job = inventory(ui, cfg, false);
    let choice = if cfg.persistent { Backend::SmolVm } else { cfg.backend };
    let resolved = resolve(&job, cfg, choice).map(|rt| rt.backend);
    let is_checking = job.get().is_none();
    let detail = match (cfg.backend, resolved) {
        _ if is_checking => "Checking local runtimes".to_owned(),
        (Backend::Auto, Ok(backend)) => format!("Auto uses {}, which is ready.", backend.label()),
        (Backend::Auto, Err(_)) => "Auto prefers smolvm where it fits the settings below.".to_owned(),
        (_, Ok(backend)) if backend != Backend::Custom => format!("{} is ready.", backend.label()),
        _ => "The program that runs the machines.".to_owned(),
    };
    let style = SelectStyle {
        width: Some(ui_row(194.0).min(ui.available_width())),
        menu_width: ui_row(330.0),
        ..Default::default()
    };
    setting_row(
        ui,
        p,
        "Backend",
        &detail,
        |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let refresh = |ui: &mut Ui| IconButton::new(Icon::RefreshCw, "Check again").show(ui, p);
            if ui.add_enabled_ui(job.get().is_some(), refresh).inner.clicked() {
                inventory(ui, cfg, true);
            }
            select(ui, p, "vm_backend", cfg.backend.label(), style, |ui| {
                for backend in Backend::ALL {
                    let (icon, detail) = match resolve(&job, cfg, backend) {
                        Ok(_) if backend == Backend::Custom => (Icon::Info, "Unverified"),
                        Ok(_) => (Icon::Check, "Ready"),
                        Err(_) if job.get().is_none() => (Icon::Info, "Checking"),
                        Err(_) => (Icon::TriangleAlert, "Setup needed"),
                    };
                    let row = MenuRow {
                        label: backend.label(),
                        icon: Some(icon),
                        detail,
                        selected: cfg.backend == backend,
                        ..Default::default()
                    };
                    if menu_row(ui, p, row).clicked() {
                        cfg.backend = backend;
                        if !matches!(backend, Backend::Auto | Backend::SmolVm) {
                            cfg.persistent = false;
                        }
                        action.config_changed = true;
                    }
                }
            });
        },
    );
    match resolved {
        Ok(Backend::Custom) => {
            ui.add_space(12.0);
            let text = "Custom runs a trusted host program. It must enforce isolation, mounts and networking itself.";
            notice(ui, p, Icon::TriangleAlert, Tone::Warning, text);
        }
        Err(hint) if !is_checking => {
            ui.add_space(12.0);
            notice(ui, p, Icon::Info, Tone::Info, hint);
        }
        _ => {}
    }
    if matches!(cfg.backend, Backend::Auto | Backend::SmolVm) {
        row_rule(ui, p);
        let detail = "One-shot uses a new machine for each task. Persistent keeps one for the workspace and needs smolvm.";
        setting_row(ui, p, "Default session", detail, |ui| {
            if let Some(mode) = segmented_control(ui, p, &[(false, "One-shot"), (true, "Persistent")], cfg.persistent) {
                cfg.persistent = mode;
                action.config_changed = true;
            }
        });
    }
    let backend = resolved.unwrap_or(choice);
    row_rule(ui, p);
    setting_row(
        ui,
        p,
        "Workspace",
        "Protect host shares files read-only or uses a disposable copy. Guests can see hidden files.",
        |ui| {
            if let Some(value) =
                segmented_control(ui, p, &[(false, "Protect host"), (true, "Read-write")], cfg.writable)
            {
                cfg.writable = value;
                action.config_changed = true;
            }
        },
    );
    row_rule(ui, p);
    setting_row(
        ui,
        p,
        "Network",
        "Allow uses runtime defaults. Offline requires a compatible backend.",
        |ui| {
            if let Some(value) = segmented_control(ui, p, &[(false, "Allow"), (true, "Offline")], cfg.offline) {
                cfg.offline = value;
                action.config_changed = true;
            }
        },
    );
    if backend == Backend::SmolVm {
        action.config_changed |= limits(ui, p, &mut cfg.limits);
    }
    row_rule(ui, p);
    let mut field = |label: &str, value: &mut String, hint: &str| {
        field_label(ui, p, label);
        action.config_changed |= text_field(
            ui,
            p,
            label,
            value,
            hint,
            ui.available_width(),
            FieldStyle {
                mono: true,
                ..Default::default()
            },
        )
        .changed();
        ui.add_space(12.0);
    };
    field(
        "Command as a JSON list, with the task added at its end",
        &mut cfg.harness,
        "Non-interactive command",
    );
    if backend == Backend::Firecracker && !cfg.offline {
        field("Preconfigured TAP device", &mut cfg.tap, "Leave blank for no network");
    }
    if matches!(backend, Backend::AppleContainer | Backend::Libkrun | Backend::SmolVm) {
        field("Image", &mut cfg.image, "Trusted OCI image");
    }
    if backend == Backend::Custom {
        field("Launcher path", &mut cfg.custom, "Absolute executable path");
        field("Extra arguments (JSON)", &mut cfg.extra_args, "[]");
    }
    ui.label(muted(p, "The machine runs the agent and its tools. Configure authentication in the runtime. Keep secrets out of arguments and the workspace."));
    ui.add_space(8.0);
    let guide = TextButton::new(ButtonKind::Secondary, "Setup and isolation limits").icon(Icon::ExternalLink);
    if guide.show(ui, p).clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(GUIDE));
    }
}

fn local_workspace(state: &AppState) -> bool {
    state.config.microvm.enabled
        && state.new_workspace.workspace_id.is_some()
        && matches!(state.connection, ConnectionState::Connected(_))
        && state.is_local_host()
        && !state.new_agent_folder().is_empty()
}

/// Opens the panel of the workspace, in the line that names its folder.
pub(super) fn entrance(ui: &mut Ui, state: &mut AppState) {
    if !local_workspace(state) {
        return;
    }
    let old = state.microvm.target.as_ref().map(|(_, _, folder)| home_relative(Path::new(folder)));
    let blocked = if state.microvm.busy() {
        Some(format!("A microVM agent still runs in {}", old.as_deref().unwrap_or("another workspace")))
    } else if !state.new_workspace_images.is_empty() {
        Some("MicroVM agents cannot take pictures".to_owned())
    } else {
        None
    };
    let button = TextButton::new(ButtonKind::Ghost, "New microVM agent")
        .icon(Icon::Server)
        .enabled(!state.creating && blocked.is_none());
    let mut response = button.show(ui, &state.palette);
    if let Some(reason) = blocked {
        response = response.on_disabled_hover_text(reason);
    } else if let Some(folder) = old.filter(|_| state.microvm.result.is_some() || state.microvm.output.is_some()) {
        response = response.on_hover_text(format!("Closes the finished job in {folder}"));
    }
    if response.clicked() {
        state.microvm = Panel {
            target: Some((
                state.daemon_url.clone(),
                state.new_workspace.workspace_id.clone().unwrap(),
                state.new_agent_folder().to_owned(),
            )),
            persistent: state.config.microvm.persistent,
            prompt: state.new_workspace.prompt.clone(),
            starts_typing: true,
            ..Default::default()
        };
        ui.ctx().request_repaint();
    }
}

fn confirm_destroy(ctx: &egui::Context, p: &Palette, pending: &mut Option<String>, name: &str) -> bool {
    if pending.as_deref() != Some(name) {
        *pending = None;
        return false;
    }
    let answer = confirm_dialog(
        ctx,
        p,
        "microvm/destroy",
        ui_row(440.0),
        "Destroy workspace machine?",
        |ui| {
            ui.label(format!(
                "This stops {name} and deletes its disks and saved RAM. Changes to shared host files remain."
            ));
        },
        TextButton::new(ButtonKind::Danger, "Destroy machine"),
    );
    if answer.is_some() {
        *pending = None;
    }
    answer == Some(true)
}

/// What the machine of a workspace is asked to do, with the words shown meanwhile.
fn doing(action: &Action) -> &'static str {
    match action {
        Action::Refresh => CHECKING,
        Action::Create => "Creating the machine",
        Action::Start => "Starting the machine",
        Action::Run(_) => "Running the task",
        Action::Suspend => "Suspending the machine",
        Action::Resume => "Resuming the machine",
        Action::Destroy => "Destroying the machine",
    }
}

const CHECKING: &str = "Checking the machine";

/// Takes the answer of a finished job. Returns whether the machine has to be looked up, which is so
/// at first and after an action that failed.
fn settle(panel: &mut Panel) -> bool {
    let Some(job) = &panel.session else {
        return true;
    };
    let Some(result) = job.get().filter(|_| !panel.settled) else {
        return false;
    };
    panel.settled = true;
    match result {
        Ok(session) => {
            if let Some(text) = &session.output {
                panel.output = Some(Ok(text.clone()));
            }
            panel.machine = Some(job.clone());
            false
        }
        Err(reason) => {
            panel.output = Some(Err(reason.clone()));
            panel.machine = None;
            panel.doing != CHECKING
        }
    }
}

/// The machine of the workspace with its controls. Returns what to do with it, and its name.
fn session_card(ui: &mut Ui, p: &Palette, panel: &mut Panel, rt: &Runtime, cfg: &Settings) -> Option<(Action, Option<String>)> {
    let busy = panel.session.as_ref().is_none_or(|job| job.get().is_none());
    let known = panel.machine.clone();
    let known = known.as_ref().and_then(|job| job.get()).and_then(|result| result.as_ref().ok());
    let machine = known.and_then(|session| session.machine.as_ref());
    let mut action = None;
    let (title, dot) = match machine {
        _ if busy => (panel.doing, p.dot_idle),
        Some(machine) => match machine.status {
            Status::Running => ("Running", p.dot_success),
            Status::Suspended => ("Suspended", p.dot_warning),
            Status::Stopped => ("Stopped", p.dot_idle),
        },
        None if known.is_some() => ("No machine yet", p.dot_idle),
        None => ("Machine unknown", p.dot_danger),
    };
    let detail = match machine {
        Some(machine) => format!("{} · {}", machine.name(), machine.limits),
        None if known.is_some() || busy => "It keeps its files from one task to the next.".to_owned(),
        None => "Check it again to go on.".to_owned(),
    };
    let matches = machine.is_none_or(|machine| machine.matches(cfg));
    card(ui, p, |ui| {
        status_row_with(ui, p, (title, &detail, p.foreground_muted, dot), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if busy {
                loading_mark(ui, p);
                return;
            }
            if IconButton::new(Icon::RefreshCw, "Check again").show(ui, p).clicked() {
                action = Some(Action::Refresh);
            }
            let Some(machine) = machine else {
                let create = TextButton::new(ButtonKind::Primary, "Create and start");
                if known.is_some() && create.show(ui, p).clicked() {
                    action = Some(Action::Create);
                }
                return;
            };
            if TextButton::new(ButtonKind::Danger, "Destroy").icon(Icon::Trash).show(ui, p).clicked() {
                panel.confirm_destroy = Some(machine.name().to_owned());
            }
            let (label, icon, enabled, next) = match machine.status {
                Status::Running => ("Suspend", Icon::Pause, rt.smol.ram && machine.branchable, Action::Suspend),
                Status::Suspended => ("Resume", Icon::Play, rt.smol.ram, Action::Resume),
                Status::Stopped => ("Start", Icon::Play, true, Action::Start),
            };
            let button = TextButton::new(ButtonKind::Secondary, label).icon(icon).enabled(matches && enabled);
            let button = button.show(ui, p).on_disabled_hover_text(if matches {
                "Needs a smolvm that can save RAM, and a machine started by it"
            } else {
                "Its settings differ from the current ones"
            });
            if button.clicked() {
                action = Some(next);
            }
        });
        if let Some(machine) = machine.filter(|_| !matches) {
            ui.add_space(12.0);
            let made = machine.configuration();
            let text = format!("This machine was made with other settings: {made}. Restore them or destroy the machine.");
            notice(ui, p, Icon::TriangleAlert, Tone::Warning, &text);
        }
        if !busy && known.is_some() && !rt.smol.ram {
            ui.add_space(8.0);
            ui.label(muted(p, "This smolvm keeps files only. A newer one can also suspend to RAM."));
        }
    });
    let name = machine.map(|machine| machine.name().to_owned());
    if let Some(name) = &name
        && confirm_destroy(ui.ctx(), p, &mut panel.confirm_destroy, name)
    {
        action = Some(Action::Destroy);
    }
    action.map(|action| (action, name))
}

/// The task with the button that starts it. Returns whether to start.
fn task_card(ui: &mut Ui, p: &Palette, panel: &mut Panel, running: bool, ready: bool) -> bool {
    let prompt = &mut panel.prompt;
    let mut start = false;
    card(ui, p, |ui| {
        ui.add_enabled_ui(!running, |ui| {
            field_label(ui, p, "Task");
            let id = Id::unique("microvm/prompt");
            let field = growing_field_with_id(ui, p, id, prompt, "Describe the task", ui.available_width());
            if std::mem::take(&mut panel.starts_typing) {
                field.request_focus();
            }
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.set_min_height(ui_row(CONTROL_HEIGHT));
            ui.spacing_mut().item_spacing.x = 12.0;
            let button = TextButton::new(ButtonKind::Primary, "Run in microVM");
            let button = busy_button(button, running).enabled(ready && !running && !prompt.trim().is_empty());
            start = button.show(ui, p).clicked();
            ui.label(muted(p, "The output appears when the task ends. It can take 30 minutes at most."));
        });
    });
    start
}

/// The rules and the size of the machine. Returns whether a limit has changed.
fn machine_card(ui: &mut Ui, p: &Palette, rt: &Runtime, cfg: &mut Settings, running: bool) -> bool {
    let workspace = if cfg.writable {
        "Agents can edit its files"
    } else {
        match rt.backend {
            Backend::Firecracker => "A disposable copy",
            Backend::DockerSandbox => "A disposable clone of the main Git checkout",
            _ => "Read-only",
        }
    };
    let network = if cfg.offline || rt.backend == Backend::Firecracker && cfg.tap.is_empty() {
        "Offline"
    } else if rt.backend == Backend::SmolVm {
        "Allowed, private addresses blocked"
    } else {
        "As the runtime sets it"
    };
    let mut changed = false;
    card(ui, p, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        fact_row(ui, p, "Runtime", rt.backend.label());
        fact_row(ui, p, "Workspace", workspace);
        fact_row(ui, p, "Network", network);
        if matches!(rt.backend, Backend::SmolVm | Backend::AppleContainer | Backend::Libkrun) {
            fact_row(ui, p, "Image", &cfg.image);
        }
        if rt.backend == Backend::Firecracker && !cfg.offline && !cfg.tap.is_empty() {
            fact_row(ui, p, "Network device", &cfg.tap);
        }
        let argv = serde_json::from_str::<Vec<String>>(&cfg.harness);
        fact_row(ui, p, "Command", &argv.map_or_else(|_| cfg.harness.clone(), |argv| argv.join(" ")));
        if rt.backend == Backend::SmolVm {
            ui.add_space(6.0);
            let id = ui.make_persistent_id("smolvm-limits");
            let mut open = ui.data(|d| d.get_temp(id)).unwrap_or(false);
            let size = cfg.limits.to_string();
            fold_row(ui, p, "Size of new machines", &mut open, |ui| {
                ui.label(muted(p, size));
            });
            ui.data_mut(|d| d.insert_temp(id, open));
            if open {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_enabled_ui(!running, |ui| changed |= limits(ui, p, &mut cfg.limits));
            }
        }
        if rt.backend == Backend::Custom {
            ui.add_space(12.0);
            let text = format!("{} is a program of this computer that TPUI cannot check.", cfg.custom);
            notice(ui, p, Icon::TriangleAlert, Tone::Warning, &text);
        }
    });
    changed
}

fn output_card(ui: &mut Ui, p: &Palette, result: &Result<String, String>) {
    let (tone, status, text) = match result {
        Ok(text) => (Tone::Success, "Completed", text),
        Err(text) => (Tone::Danger, "Failed", text),
    };
    card(ui, p, |ui| {
        ui.horizontal(|ui| {
            ui.set_min_height(ui_row(24.0));
            badge(ui, p, tone, status);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| copy_button(ui, p, "Copy the output", text));
        });
        ui.add_space(8.0);
        code_well_frame(&p.on_card()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let text = if text.trim().is_empty() { "No output" } else { text.trim_end() };
            let text = RichText::new(text).font(ui_mono(12.0)).color(p.foreground);
            ui.add(egui::Label::new(text).wrap().selectable(true));
        });
    });
}

// A separate editor keeps send shortcuts and plugin commands out of the daemon composer.
pub(super) fn show_panel(ui: &mut Ui, state: &mut AppState) -> Option<f32> {
    let (host, workspace, folder) = state.microvm.target.as_ref()?;
    if host != &state.daemon_url || Some(workspace) != state.new_workspace.workspace_id.as_ref() {
        return None;
    }
    let folder = folder.clone();
    let p = &state.palette;
    let available = local_workspace(state) && folder == state.new_agent_folder();
    let cfg = &mut state.config.microvm;
    let mut changed = false;
    let panel = &mut state.microvm;
    let (mut back, mut open_settings) = (false, false);
    let content = |ui: &mut Ui| {
        let running = panel.busy();
        page_header(ui, p, "MicroVM agent", &home_relative(Path::new(&folder)), |ui| {
            let button = TextButton::new(ButtonKind::Secondary, "Back to chat").icon(Icon::ArrowLeft).enabled(!running);
            back = button.show(ui, p).clicked();
        });
        let supports_sessions = matches!(cfg.backend, Backend::Auto | Backend::SmolVm);
        if supports_sessions || panel.persistent {
            let modes = [(false, "One-shot"), (true, "Persistent")];
            let picked = ui.add_enabled_ui(!running, |ui| segmented_control(ui, p, &modes, panel.persistent));
            if let Some(persistent) = picked.inner {
                panel.persistent = persistent;
                panel.session = None;
                panel.machine = None;
                panel.output = None;
                panel.confirm_destroy = None;
            }
            ui.add_space(4.0);
            ui.label(muted(
                p,
                if panel.persistent {
                    "Tasks run in one smolvm machine of this workspace, which stays as it is when you leave."
                } else {
                    "Each task runs in a new machine that is gone afterwards."
                },
            ));
            ui.add_space(12.0);
        }
        let check = available.then(|| inventory(ui, cfg, false));
        if check.as_ref().is_some_and(|job| job.get().is_none()) {
            loading_row(ui, p, "Checking local runtimes");
            return;
        }
        let runtime = check
            .as_ref()
            .ok_or("MicroVMs are disabled or the local workspace has changed.")
            .and_then(|job| {
                if !panel.persistent {
                    resolve(job, cfg, cfg.backend)
                } else if supports_sessions {
                    resolve(job, cfg, Backend::SmolVm)
                } else {
                    Err("Select smolvm or Auto in Settings to use a persistent session.")
                }
            });
        let rt = match runtime {
            Ok(rt) => rt.clone(),
            Err(reason) => {
                notice(ui, p, Icon::TriangleAlert, Tone::Warning, reason);
                ui.add_space(12.0);
                let button = TextButton::new(ButtonKind::Secondary, "Open Experimental settings").icon(Icon::Settings);
                open_settings = button.show(ui, p).clicked();
                return;
            }
        };
        if panel.persistent {
            let look_up = settle(panel);
            let mut todo = session_card(ui, p, panel, &rt, cfg);
            ui.add_space(12.0);
            let is_running = panel.doing == doing(&Action::Run(String::new())) && panel.busy();
            let known = panel.machine.as_ref().and_then(|job| job.get()).and_then(|result| result.as_ref().ok());
            let machine = known.and_then(|session| session.machine.as_ref());
            let ready = !panel.busy() && machine.is_some_and(|m| m.status == Status::Running && m.matches(cfg));
            let name = machine.map(|machine| machine.name().to_owned());
            if task_card(ui, p, panel, is_running, ready) {
                todo = Some((Action::Run(panel.prompt.clone()), name));
            }
            if look_up {
                todo = Some((Action::Refresh, None));
            }
            if let Some((action, expected)) = todo {
                if !look_up {
                    panel.output = None;
                }
                panel.confirm_destroy = None;
                panel.settled = false;
                panel.doing = doing(&action);
                panel.session = Some(smol::submit(ui.ctx().clone(), rt.clone(), cfg.clone(), folder.clone(), expected, action));
                ui.ctx().request_repaint();
            }
            if let Some(result) = &panel.output {
                ui.add_space(12.0);
                output_card(ui, p, result);
            }
        } else {
            if task_card(ui, p, panel, running, true) {
                let job = microvm::launch(ui.ctx().clone(), rt.clone(), cfg.clone(), folder.clone(), panel.prompt.clone());
                panel.result = Some((rt.backend, job));
            }
            if let Some(result) = panel.result.as_ref().and_then(|(_, job)| job.get()) {
                ui.add_space(12.0);
                output_card(ui, p, result);
            }
        }
        section_gap(ui);
        section_heading(ui, p, "Machine", "Change these in Settings → Experimental.");
        changed |= machine_card(ui, p, &rt, cfg, running);
    };
    let response = egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(p.surface0))
        .show(ui, |ui| page(ui, "microvm", PAGE_WIDTH, content));
    if back {
        *panel = Default::default();
    }
    if changed {
        state.config.save();
    }
    if open_settings {
        super::settings::open_section_for_target("settings.microvm", &mut state.config.settings_level);
        state.active_view = ActiveView::Settings;
    }
    Some(response.response.rect.bottom())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destroy_needs_a_separate_click_for_the_same_machine() {
        let (ctx, state) = crate::ui::tests::test_ctx_and_state();
        let mut pending = Some("tp-old".to_owned());
        let mut accepted = false;
        let mut frame = |time, events, pending: &mut Option<String>| {
            let input = egui::RawInput {
                time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(700.0, 500.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |_| {
                accepted |= confirm_destroy(&ctx, &state.palette, pending, "tp-current");
            });
            output.textures_delta.clear();
            let position = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Destroy machine" => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            });
            (accepted, position)
        };
        assert!(!frame(0.0, vec![], &mut pending).0);
        assert!(pending.is_none());
        pending = Some("tp-current".into());
        frame(0.1, vec![], &mut pending);
        let at = frame(0.2, vec![], &mut pending).1.unwrap();
        let cancel = crate::ui::tests::key_press(egui::Key::Escape);
        assert!(!frame(0.3, cancel, &mut pending).0);
        assert!(pending.is_none());
        let click = |pressed| {
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        frame(1.0, click(true), &mut pending);
        frame(1.03, click(false), &mut pending);
        pending = Some("tp-current".into());
        frame(1.06, vec![], &mut pending);
        frame(1.09, click(true), &mut pending);
        assert!(!frame(1.12, click(false), &mut pending).0);
        assert!(pending.is_some());
        frame(2.0, click(true), &mut pending);
        assert!(frame(2.03, click(false), &mut pending).0);
        assert!(pending.is_none());
    }

    #[test]
    fn a_failed_action_keeps_its_reason_and_looks_the_machine_up_once() {
        let answer = |reason: &str| Some(Job::from(std::sync::OnceLock::from(Err(reason.to_owned()))));
        let mut panel = Panel::default();
        assert!(settle(&mut panel), "nothing is known at first");
        panel.session = answer("no model is configured");
        panel.doing = doing(&Action::Run(String::new()));
        assert!(settle(&mut panel));
        assert_eq!(panel.output, Some(Err("no model is configured".into())));
        panel.session = answer("smolvm is gone");
        panel.doing = doing(&Action::Refresh);
        panel.settled = false;
        assert!(!settle(&mut panel), "a failed check must not repeat itself");
        assert_eq!(panel.output, Some(Err("smolvm is gone".into())));
        assert!(!settle(&mut panel));
    }

    #[test]
    fn typing_starts_right_after_the_panel_is_opened() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        state.connection = ConnectionState::Connected(Default::default());
        state.daemon_url = "ws://localhost:6768/ws".into();
        state.new_workspace.workspace_id = Some("work".into());
        let workspace = crate::protocol::WorkspaceDescriptor {
            id: "work".into(),
            workspace_directory: Some("/repo".into()),
            ..Default::default()
        };
        state.workspaces.insert("work".into(), workspace);
        state.config.microvm.enabled = true;
        state.config.microvm.backend = Backend::Custom;
        state.config.microvm.custom = "/launcher".into();
        let found: Job<Report> = Job::default();
        assert!(found.set(Ok(Report::of_custom("/launcher"))).is_ok());
        ctx.data_mut(|d| {
            d.insert_temp(inventory_id(), found);
        });
        let mut time = 0.0;
        let mut frame = |events, state: &mut AppState| {
            time += 0.1;
            let input = egui::RawInput {
                time: Some(time),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                if show_panel(ui, state).is_none() {
                    entrance(ui, state);
                }
            });
            output.textures_delta.clear();
            output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "New microVM agent" => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
        };
        let pos = frame(vec![], &mut state).unwrap();
        frame(vec![egui::Event::PointerMoved(pos)], &mut state);
        for pressed in [true, false] {
            let button = egui::PointerButton::Primary;
            let modifiers = egui::Modifiers::NONE;
            frame(vec![egui::Event::PointerButton { pos, button, pressed, modifiers }], &mut state);
        }
        assert!(frame(vec![], &mut state).is_none(), "the panel did not open");
        frame(vec![egui::Event::Text("Fix the build".into())], &mut state);
        assert_eq!(state.microvm.prompt, "Fix the build");
    }

    #[test]
    fn one_shot_panel_is_local_and_separate_from_normal_send() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        state.connection = ConnectionState::Connected(Default::default());
        state.new_workspace.workspace_id = Some("work".into());
        state.new_workspace.prompt = "normal chat".into();
        state.workspaces.insert(
            "work".into(),
            crate::protocol::WorkspaceDescriptor {
                id: "work".into(),
                workspace_directory: Some("/repo".into()),
                ..Default::default()
            },
        );
        assert!(!local_workspace(&state));
        state.config.microvm.enabled = true;
        assert!(local_workspace(&state));
        state.daemon_url = "wss://remote.test/ws".into();
        assert!(!local_workspace(&state));
        state.daemon_url = "ws://localhost:6768/ws".into();
        state.microvm.target = Some((state.daemon_url.clone(), "work".into(), "/repo".into()));
        state.microvm.prompt = "guest draft".into();
        let failure = Job::default();
        failure.set(Err("Launch failed".into())).unwrap();
        state.microvm.result = Some((Backend::Tart, failure));
        let mut input = egui::RawInput::default();
        input.events = crate::ui::tests::key_press(egui::Key::Enter);
        let mut out = ctx.run_ui(input, |ui| {
            assert!(show_panel(ui, &mut state).is_some());
        });
        out.textures_delta.clear();
        assert_eq!(state.microvm.prompt, "guest draft");
        assert_eq!(state.new_workspace.prompt, "normal chat");
        assert!(!state.creating);
        state.new_workspace.workspace_id = None;
        assert!(!local_workspace(&state));
        ctx.run_ui(Default::default(), |ui| assert!(show_panel(ui, &mut state).is_none()))
            .textures_delta
            .clear();
    }
}
