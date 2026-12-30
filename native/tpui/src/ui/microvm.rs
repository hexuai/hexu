use super::settings::{SettingsAction, field_label, row_rule, setting_row};
use super::widgets::{
    ButtonKind, FieldStyle, IconButton, MenuRow, SelectStyle, TextButton, Tone, badge, card, growing_field, menu_row, muted,
    notice, segmented_control, select, text_field,
};
use crate::icons::Icon;
use crate::microvm::{self, Job, MicroVmBackend as Backend, Report, Runtime, Settings};
use crate::state::{AppState, ConnectionState};
use crate::theme::{Palette, ui_row};
use egui::{Id, Ui};

const GUIDE: &str = "https://github.com/maci0/turbopaseo/blob/main/docs/research/agent-microvms.md";

fn inventory(ui: &Ui, cfg: &Settings, refresh: bool) -> Job<Report> {
    let id = Id::unique("microvm/inventory");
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

pub(super) fn settings(ui: &mut Ui, p: &Palette, cfg: &mut Settings, action: &mut SettingsAction) {
    ui.add_space(12.0);
    let job = inventory(ui, cfg, false);
    let style = SelectStyle {
        width: Some(ui_row(194.0).min(ui.available_width())),
        menu_width: ui_row(330.0),
        ..Default::default()
    };
    setting_row(
        ui,
        p,
        "Backend",
        "Auto prefers Firecracker on Linux and Tart on Mac.",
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
                        action.config_changed = true;
                    }
                }
            });
        },
    );
    ui.add_space(8.0);
    let resolved = resolve(&job, cfg, cfg.backend);
    let backend = resolved.map_or(cfg.backend, |rt| rt.backend);
    match resolved {
        Ok(_) if backend == Backend::Custom => notice(
            ui,
            p,
            Icon::TriangleAlert,
            Tone::Warning,
            "Custom runs a trusted host program. It must enforce isolation, mounts and networking itself.",
        ),
        Ok(_) => notice(
            ui,
            p,
            Icon::Check,
            Tone::Success,
            &format!("{} ready for a launch attempt", backend.label()),
        ),
        Err(hint) => notice(ui, p, Icon::Info, Tone::Info, hint),
    }
    if resolved.is_ok() {
        ui.add_space(6.0);
        ui.label(muted(p, format!("{}. One-shot jobs do not save VM state.", backend.suspend())));
    }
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
        ui.add_space(8.0);
    };
    field(
        "Guest command (JSON argv, prompt appended)",
        &mut cfg.harness,
        "Non-interactive command",
    );
    if backend == Backend::Firecracker && !cfg.offline {
        field("Preconfigured TAP device", &mut cfg.tap, "Leave blank for no network");
    }
    if matches!(backend, Backend::AppleContainer | Backend::Libkrun | Backend::SmolVm) {
        field("Guest image", &mut cfg.image, "Trusted OCI image");
    }
    if backend == Backend::Custom {
        field("Launcher path", &mut cfg.custom, "Absolute executable path");
        field("Extra arguments (JSON)", &mut cfg.extra_args, "[]");
    }
    ui.label(muted(p, "The guest runs the agent and its tools. Configure authentication in the runtime. Keep secrets out of arguments and the workspace."));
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

pub(super) fn entrance(ui: &mut Ui, state: &mut AppState) {
    if !local_workspace(state) {
        return;
    }
    if let Some((_, _, folder)) = &state.microvm.target {
        ui.label(muted(&state.palette, format!("MicroVM job open in {folder}")));
        if state.microvm.result.as_ref().is_none_or(|(_, job)| job.get().is_some())
            && TextButton::new(ButtonKind::Secondary, "Dismiss previous job")
                .show(ui, &state.palette)
                .clicked()
        {
            state.microvm = Default::default();
        }
        return;
    }
    ui.add_enabled_ui(!state.creating && state.new_workspace_images.is_empty(), |ui| {
        if TextButton::new(ButtonKind::Secondary, "New microVM agent")
            .icon(Icon::Sparkles)
            .show(ui, &state.palette)
            .clicked()
        {
            state.microvm.target = Some((
                state.daemon_url.clone(),
                state.new_workspace.workspace_id.clone().unwrap(),
                state.new_agent_folder().to_owned(),
            ));
            state.microvm.prompt.clone_from(&state.new_workspace.prompt);
        }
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
    let cfg = &state.config.microvm;
    let available = local_workspace(state) && folder == state.new_agent_folder();
    let panel = &mut state.microvm;
    let mut back = false;
    let response = egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(p.surface0).inner_margin(16))
        .show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let running = panel.result.as_ref().is_some_and(|(_, job)| job.get().is_none());
                ui.horizontal_wrapped(|ui| {
                    badge(ui, p, Tone::Accent, "MicroVM");
                    ui.label(muted(p, &folder));
                    back = ui
                        .add_enabled_ui(!running, |ui| {
                            TextButton::new(ButtonKind::Ghost, "Back to chat").show(ui, p)
                        })
                        .inner
                        .clicked();
                });
                ui.add_space(12.0);
                card(ui, p, |ui| {
                    let check = available.then(|| inventory(ui, cfg, false));
                    let runtime = check
                        .as_ref()
                        .ok_or("MicroVMs are disabled or the local workspace has changed.")
                        .and_then(|job| resolve(job, cfg, cfg.backend));
                    match runtime {
                        Err(reason) => notice(ui, p, Icon::Info, Tone::Warning, reason),
                        Ok(rt) => {
                            let access = if cfg.writable {
                                "Can edit host files"
                            } else if rt.backend == Backend::Firecracker {
                                "Disposable copy"
                            } else if rt.backend == Backend::DockerSandbox {
                                "Disposable clone (main Git checkout only)"
                            } else {
                                "Read-only workspace"
                            };
                            let network = if cfg.offline || rt.backend == Backend::Firecracker && cfg.tap.is_empty() {
                                "Offline"
                            } else {
                                "Runtime network defaults"
                            };
                            ui.label(muted(p, format!("{} · {access} · {network}", rt.backend.label())));
                            if matches!(rt.backend, Backend::SmolVm | Backend::AppleContainer | Backend::Libkrun) {
                                ui.label(muted(p, format!("Image · {}", cfg.image)));
                            }
                            if rt.backend == Backend::Firecracker && !cfg.offline && !cfg.tap.is_empty() {
                                ui.label(muted(p, format!("Network device · {}", cfg.tap)));
                            }
                            if rt.backend == Backend::Custom {
                                notice(
                                    ui,
                                    p,
                                    Icon::TriangleAlert,
                                    Tone::Warning,
                                    &format!("Unverified host launcher: {}", cfg.custom),
                                );
                            }
                        }
                    }
                    ui.label(muted(
                        p,
                        format!(
                            "One text prompt · {} · output appears on exit · 30 minute limit",
                            cfg.harness
                        ),
                    ));
                    ui.add_space(8.0);
                    ui.add_enabled_ui(!running, |ui| {
                        growing_field(
                            ui,
                            p,
                            "vm_prompt",
                            &mut panel.prompt,
                            "Describe the task",
                            ui.available_width(),
                        );
                    });
                    ui.add_space(8.0);
                    if let Ok(rt) = runtime
                        && ui
                            .add_enabled_ui(!running && !panel.prompt.trim().is_empty(), |ui| {
                                TextButton::new(ButtonKind::Primary, "Run in microVM").show(ui, p)
                            })
                            .inner
                            .clicked()
                    {
                        let job = microvm::launch(
                            ui.ctx().clone(),
                            rt.clone(),
                            cfg.clone(),
                            folder.clone(),
                            panel.prompt.clone(),
                        );
                        panel.result = Some((rt.backend, job));
                    }
                });
                if let Some((backend, job)) = &panel.result {
                    ui.add_space(12.0);
                    let (tone, status) = match job.get() {
                        None => (Tone::Info, "Running"),
                        Some(Err(_)) => (Tone::Danger, "Failed"),
                        Some(Ok(_)) => (Tone::Success, "Completed"),
                    };
                    badge(ui, p, tone, &format!("{} · {status}", backend.label()));
                    if let Some(Ok(text) | Err(text)) = job.get() {
                        ui.add(
                            egui::Label::new(egui::RichText::new(text).monospace().color(p.foreground))
                                .wrap()
                                .selectable(true),
                        );
                    }
                }
            });
        });
    if back {
        *panel = Default::default();
    }
    Some(response.response.rect.bottom())
}

#[cfg(test)]
mod tests {
    use super::*;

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
