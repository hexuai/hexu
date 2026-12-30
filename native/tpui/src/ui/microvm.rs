use super::settings::{SettingsAction, field_label, row_rule, setting_row, slider_row};
use super::widgets::{
    ButtonKind, FieldStyle, IconButton, TextButton, Tone, badge, card, confirm_dialog, growing_field, muted, notice,
    paint_icon, segmented_control, text_field,
};
use crate::icons::Icon;
use crate::microvm::smol::{self, Action, Status};
use crate::microvm::{self, Job, Panel, Runtime, Settings};
use crate::state::{ActiveView, AppState, ConnectionState};
use crate::theme::{Palette, ui_row};
use egui::{Id, Ui};

const GUIDE: &str = "https://github.com/maci0/turbopaseo/blob/main/docs/research/agent-microvms.md";

fn inventory(ui: &Ui, refresh: bool) -> Job<Runtime> {
    let id = Id::unique("microvm/inventory");
    if !refresh && let Some(job) = ui.data(|d| d.get_temp(id)) {
        return job;
    }
    let job = microvm::check(ui.ctx().clone());
    ui.data_mut(|d| d.insert_temp(id, job.clone()));
    job
}

fn resolve<'a>(job: &'a Job<Runtime>, cfg: &Settings) -> Result<&'a Runtime, &'a str> {
    let runtime = job.get().ok_or("Checking smolvm")?.as_ref().map_err(String::as_str)?;
    runtime.policy(cfg)?;
    Ok(runtime)
}

fn limits(ui: &mut Ui, p: &Palette, limits: &mut smol::Limits) -> bool {
    use smol::Limits;
    let default = Limits::default();
    let mut changed = false;
    for (title, description, field, range, reset, step, unit) in [
        (
            "CPUs",
            "Maximum virtual CPUs.",
            &mut limits.cpus,
            Limits::CPUS,
            default.cpus,
            1.0,
            "",
        ),
        (
            "Memory",
            "Maximum guest RAM.",
            &mut limits.memory_mib,
            Limits::MEMORY,
            default.memory_mib,
            512.0,
            " MiB",
        ),
        (
            "Disk",
            "Storage for image layers and guest data.",
            &mut limits.disk_gib,
            Limits::DISK,
            default.disk_gib,
            1.0,
            " GiB",
        ),
    ] {
        row_rule(ui, p);
        let mut value = *field as f32;
        if slider_row(
            ui,
            p,
            (title, description),
            &mut value,
            *range.start() as f32..=*range.end() as f32,
            reset as f32,
            (step, unit),
        ) {
            *field = value as u32;
            changed = true;
        }
    }
    changed
}

pub(super) fn settings(ui: &mut Ui, p: &Palette, cfg: &mut Settings, action: &mut SettingsAction) {
    ui.add_space(12.0);
    let job = inventory(ui, false);
    setting_row(ui, p, "smolvm", "Install smolvm on the machine running TPUI.", |ui| {
        if ui
            .add_enabled_ui(job.get().is_some(), |ui| IconButton::new(Icon::RefreshCw, "Check again").show(ui, p))
            .inner
            .clicked()
        {
            inventory(ui, true);
        }
    });
    match resolve(&job, cfg) {
        Ok(_) => notice(ui, p, Icon::Check, Tone::Success, "smolvm ready for a launch attempt"),
        Err(hint) => notice(ui, p, Icon::Info, Tone::Info, hint),
    }
    setting_row(ui, p, "Default session", "Persistent sessions keep the guest between prompts.", |ui| {
        if let Some(mode) = segmented_control(ui, p, &[(false, "One-shot"), (true, "Persistent")], cfg.persistent) {
            cfg.persistent = mode;
            action.config_changed = true;
        }
    });
    row_rule(ui, p);
    setting_row(ui, p, "Workspace", "Protect host shares files read-only. Guests can see hidden files.", |ui| {
        if let Some(value) = segmented_control(ui, p, &[(false, "Protect host"), (true, "Read-write")], cfg.writable) {
            cfg.writable = value;
            action.config_changed = true;
        }
    });
    row_rule(ui, p);
    setting_row(ui, p, "Network", "Allow enables guest networking with private addresses blocked.", |ui| {
        if let Some(value) = segmented_control(ui, p, &[(false, "Allow"), (true, "Offline")], cfg.offline) {
            cfg.offline = value;
            action.config_changed = true;
        }
    });
    ui.label(muted(p, "smolvm limits apply to new machines only."));
    action.config_changed |= limits(ui, p, &mut cfg.limits);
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
            FieldStyle { mono: true, ..Default::default() },
        )
        .changed();
        ui.add_space(8.0);
    };
    field("Guest command (JSON argv, prompt appended)", &mut cfg.harness, "Non-interactive command");
    field("Guest image", &mut cfg.image, "Trusted OCI image");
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
    if !local_workspace(state) || state.composer_microvm.busy() || state.manager_microvm_busy() {
        return;
    }
    if let Some((_, _, folder)) = &state.microvm.target {
        ui.label(muted(&state.palette, format!("MicroVM job open in {folder}")));
        if !state.microvm.busy()
            && TextButton::new(ButtonKind::Secondary, "Dismiss previous job").show(ui, &state.palette).clicked()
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
            state.microvm.persistent = state.config.microvm.persistent;
            state.microvm.prompt.clone_from(&state.new_workspace.prompt);
        }
    });
}

pub(super) fn confirm_destroy(ctx: &egui::Context, p: &Palette, pending: &mut Option<String>, name: &str) -> bool {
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

fn session_controls(ui: &mut Ui, p: &Palette, panel: &mut Panel, rt: &Runtime, cfg: &Settings, folder: &str) -> bool {
    let mut action = None;
    let mut expected = None;
    let session = match &panel.session {
        None => {
            action = Some(Action::Refresh);
            None
        }
        Some(job) => match job.get() {
            None => {
                ui.label(muted(p, "Waiting for smolvm…"));
                return false;
            }
            Some(Err(reason)) => {
                notice(ui, p, Icon::TriangleAlert, Tone::Danger, reason);
                None
            }
            Some(Ok(session)) => Some(session),
        },
    };
    if let Some(session) = session {
        if let Some(machine) = &session.machine {
            let name = machine.name();
            let (icon, status) = match machine.status {
                Status::Running => (Icon::CirclePlay, "Running"),
                Status::Suspended => (Icon::CirclePause, "Suspended"),
                Status::Stopped => (Icon::CircleStop, "Stopped"),
            };
            ui.horizontal_wrapped(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(16.0), egui::Sense::hover());
                paint_icon(ui, icon, rect.center(), 16.0, p.foreground);
                let label = format!("{status} · {name}");
                ui.label(&label)
                    .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label.as_str()));
            });
            ui.label(muted(p, format!("Active · {}", machine.limits)));
            let matches = machine.matches(cfg);
            if !matches {
                notice(
                    ui,
                    p,
                    Icon::TriangleAlert,
                    Tone::Warning,
                    &format!(
                        "Current machine · {}. Restore these settings or destroy the machine.",
                        machine.configuration()
                    ),
                );
            }
            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(matches, |ui| {
                    if machine.status == Status::Running
                        && ui
                            .add_enabled_ui(!panel.prompt.trim().is_empty(), |ui| {
                                TextButton::new(ButtonKind::Primary, "Run in microVM").show(ui, p)
                            })
                            .inner
                            .clicked()
                    {
                        action = Some(Action::Run(panel.prompt.clone()));
                    }
                    let (label, icon, enabled, next) = match machine.status {
                        Status::Running => (
                            "Suspend",
                            Icon::Pause,
                            rt.smol.ram && machine.branchable,
                            Action::Suspend,
                        ),
                        Status::Suspended => ("Resume", Icon::Play, rt.smol.ram, Action::Resume),
                        Status::Stopped => ("Start", Icon::Play, true, Action::Start),
                    };
                    if ui
                        .add_enabled_ui(enabled, |ui| {
                            TextButton::new(ButtonKind::Secondary, label).icon(icon).show(ui, p)
                        })
                        .inner
                        .clicked()
                    {
                        action = Some(next);
                    }
                });
                if TextButton::new(ButtonKind::Danger, "Destroy")
                    .icon(Icon::Trash)
                    .show(ui, p)
                    .clicked()
                {
                    panel.confirm_destroy = Some(name.to_owned());
                }
            });
            if confirm_destroy(ui.ctx(), p, &mut panel.confirm_destroy, name) {
                action = Some(Action::Destroy);
            }
            if action.is_some() {
                expected = Some(name.to_owned());
            }
            if !rt.smol.ram || machine.status == Status::Running && !machine.branchable {
                ui.label(muted(
                    p,
                    "RAM suspend and resume require a compatible smolvm and a branchable start.",
                ));
            }
        } else {
            ui.label(muted(p, "No machine for this workspace."));
            if !rt.smol.ram {
                ui.label(muted(
                    p,
                    "This version of smolvm supports disk persistence only. Update for RAM suspend and resume.",
                ));
            }
            if TextButton::new(ButtonKind::Primary, "Create and start")
                .show(ui, p)
                .clicked()
            {
                action = Some(Action::Create);
            }
        }
    }
    if TextButton::new(ButtonKind::Ghost, "Refresh status")
        .icon(Icon::RefreshCw)
        .show(ui, p)
        .clicked()
    {
        action = Some(Action::Refresh);
    }
    if let Some(text) = session.and_then(|s| s.output.as_ref()) {
        badge(ui, p, Tone::Success, "Completed");
        ui.add(
            egui::Label::new(egui::RichText::new(text).monospace().color(p.foreground))
                .wrap()
                .selectable(true),
        );
    }
    if let Some(action) = action {
        panel.confirm_destroy = None;
        panel.session = Some(smol::submit(
            ui.ctx().clone(),
            rt.clone(),
            cfg.clone(),
            folder.to_owned(),
            expected,
            action,
        ));
        ui.ctx().request_repaint();
        return true;
    }
    false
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
    let mut refresh_composer = false;
    let panel = &mut state.microvm;
    let mut back = false;
    let return_to_chat = panel.return_to_chat;
    let response =
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.surface0).inner_margin(16)).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                let running = panel.busy();
                ui.horizontal_wrapped(|ui| {
                    badge(ui, p, Tone::Accent, "MicroVM");
                    ui.label(muted(p, &folder));
                    back = ui
                        .add_enabled_ui(!running, |ui| TextButton::new(ButtonKind::Ghost, "Back to chat").show(ui, p))
                        .inner
                        .clicked();
                });
                ui.add_space(12.0);
                card(ui, p, |ui| {
                    if let Some(persistent) = ui
                        .add_enabled_ui(!running, |ui| {
                            segmented_control(
                                ui,
                                p,
                                &[(false, "One-shot"), (true, "Persistent smolvm")],
                                panel.persistent,
                            )
                        })
                        .inner
                    {
                        panel.persistent = persistent;
                        panel.session = None;
                        panel.confirm_destroy = None;
                    }
                    let check = available.then(|| inventory(ui, false));
                    let runtime = check
                        .as_ref()
                        .ok_or("MicroVMs are disabled or the local workspace has changed.")
                        .and_then(|job| resolve(job, cfg));
                    match runtime {
                        Err(reason) => notice(ui, p, Icon::Info, Tone::Warning, reason),
                        Ok(_) => {
                            let access = if cfg.writable { "Read-write" } else { "Protect host" };
                            let network = if cfg.offline { "Offline" } else { "Allow · private addresses blocked" };
                            ui.label(muted(p, format!("smolvm · {access} · {network}")));
                            ui.label(muted(p, format!("Image · {}", cfg.image)));
                            let summary = format!("New machines · {}", cfg.limits);
                            ui.add_enabled_ui(!running, |ui| {
                                egui::CollapsingHeader::new(summary)
                                    .id_salt("smolvm-limits")
                                    .show(ui, |ui| changed |= limits(ui, p, &mut cfg.limits));
                            });
                        }
                    }
                    if panel.persistent {
                        ui.label(muted(
                            p,
                            "Each prompt runs a new command. The machine stays in its current state when you leave.",
                        ));
                    }
                    ui.label(muted(p, format!("{} · output appears on exit · 30 minute limit", cfg.harness)));
                    ui.add_space(8.0);
                    ui.add_enabled_ui(!running, |ui| {
                        growing_field(ui, p, "vm_prompt", &mut panel.prompt, "Describe the task", ui.available_width());
                    });
                    ui.add_space(8.0);
                    if panel.persistent {
                        if let Ok(rt) = runtime {
                            refresh_composer = session_controls(ui, p, panel, rt, cfg, &folder);
                        }
                    } else if let Ok(rt) = runtime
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
                        panel.result = Some(job);
                    }
                });
                if !panel.persistent
                    && let Some(job) = &panel.result
                {
                    ui.add_space(12.0);
                    let (tone, status) = match job.get() {
                        None => (Tone::Info, "Running"),
                        Some(Err(_)) => (Tone::Danger, "Failed"),
                        Some(Ok(_)) => (Tone::Success, "Completed"),
                    };
                    badge(ui, p, tone, &format!("smolvm · {status}"));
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
    if refresh_composer || back {
        state.composer_microvm.refresh();
    }
    if back {
        *panel = Default::default();
        if return_to_chat {
            state.open_view(ActiveView::Conversation);
        }
    }
    if changed {
        state.config.save();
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
        state.microvm.result = Some(failure);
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
        ctx.run_ui(Default::default(), |ui| assert!(show_panel(ui, &mut state).is_none())).textures_delta.clear();
    }
}
