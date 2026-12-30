use super::detail_render::code_well_frame;
use super::plugins::PAGE_WIDTH;
use super::settings::{
    SettingsAction, field_label, row_rule, section_gap, section_heading, setting_row, slider_row, status_row_with,
};
use super::widgets::{
    ButtonKind, CONTROL_HEIGHT, FieldStyle, IconButton, TextButton, Tone, badge, busy_button, card,
    confirm_dialog, copy_button, fact_row, fold_row, growing_field_with_id, loading_mark, loading_row, muted, notice,
    page, page_header, segmented_control, text_field, tooltip,
};
use crate::display::home_relative;
use crate::icons::Icon;
use crate::microvm::smol::{self, Action, Status};
use crate::microvm::{self, CheckStatus, DEFAULT_IMAGE, DEFAULT_IMAGE_VERSION, Job, Panel, Runtime, Settings, Setup};
use crate::state::{ActiveView, AppState, ConnectionState};
use crate::theme::{Palette, ui_mono, ui_row};
use egui::{Align, Id, Layout, RichText, Role, Ui, WidgetInfo};
use std::path::Path;

const GUIDE: &str = "https://github.com/maci0/turbopaseo/blob/main/docs/research/agent-microvms.md";
const LOGIN_GUIDE: &str = "https://github.com/maci0/turbopaseo/blob/main/docs/research/agent-microvms.md#log-in-inside-the-machine";
const LOCAL_BUILD: &str = "https://github.com/maci0/turbopaseo/blob/main/docs/research/agent-microvms.md#build-an-image-with-tools";
const ALPINE_NOTICE: &str = "The default image uses Alpine Linux. glibc-only programs won't run on Alpine. Git, curl and ripgrep are absent.";

fn guide_button(ui: &mut Ui, p: &Palette, label: &str, url: &str) {
    if TextButton::new(ButtonKind::Secondary, label).icon(Icon::ExternalLink).show(ui, p).clicked()
        && let Err(reason) = crate::browser::open_link(ui.ctx(), url, None, false)
    {
        notice(ui, p, Icon::TriangleAlert, Tone::Warning, &reason);
    }
}

fn default_image_details(ui: &mut Ui, p: &Palette) {
    ui.label(muted(p, format!(
        "OpenCode {DEFAULT_IMAGE_VERSION} · MIT · 141.5 MB compressed (linux/amd64), 140.2 MB compressed (linux/arm64)"
    )));
    ui.add(egui::Label::new(RichText::new(DEFAULT_IMAGE).font(ui_mono(12.0)).color(p.foreground))
        .wrap().selectable(true));
}

fn image_field(ui: &mut Ui, p: &Palette, cfg: &mut Settings) -> bool {
    let is_default = cfg.image == DEFAULT_IMAGE;
    field_label(ui, p, "Image");
    let mut custom = String::new();
    let value = if is_default { &mut custom } else { &mut cfg.image };
    let changed = text_field(
        ui, p, "Image", value, "Default image", ui.available_width(),
        FieldStyle { mono: true, ..Default::default() },
    ).changed();
    if changed && is_default && !custom.trim().is_empty() {
        cfg.image = custom;
    }
    let reset = TextButton::new(ButtonKind::Secondary, "Reset to default")
        .enabled(cfg.image != DEFAULT_IMAGE).show(ui, p).clicked();
    if reset || (changed && cfg.image.trim().is_empty()) {
        cfg.reset_image();
    }
    changed || reset
}

fn image_release(ui: &mut Ui, p: &Palette) {
    let id = ui.make_persistent_id("opencode-release");
    let job: Option<Job<Option<semver::Version>>> = ui.data(|d| d.get_temp(id));
    let busy = job.as_ref().is_some_and(|job| job.get().is_none());
    let button = TextButton::new(ButtonKind::Secondary, "Check for newer OpenCode").enabled(!busy);
    if busy_button(button, busy).show(ui, p).clicked() {
        let job = microvm::check_image_release(ui.ctx().clone());
        ui.data_mut(|d| d.insert_temp(id, job));
    }
    match job.as_ref().and_then(|job| job.get()) {
        Some(Ok(Some(version))) => {
            ui.label(muted(p, "To use a newer release, verify its OCI digest and enter the pinned reference in Image."));
            guide_button(ui, p, &format!("OpenCode {version} release"),
                &format!("https://github.com/anomalyco/opencode/releases/tag/v{version}"));
        }
        Some(Ok(None)) => { ui.label(muted(p, "The bundled OpenCode version is current.")); }
        Some(Err(reason)) => status_line(ui, p, Icon::TriangleAlert, Tone::Warning,
            &format!("Could not check OpenCode releases: {reason}")),
        None => {}
    }
}

fn alpine_notice(ui: &mut Ui, p: &Palette) {
    status_line(ui, p, Icon::TriangleAlert, Tone::Warning, ALPINE_NOTICE);
}

fn image_test(ui: &mut Ui, p: &Palette, cfg: &Settings) {
    let id = ui.make_persistent_id("opencode-test-run");
    let job: Option<Job<String>> = ui.data(|d| d.get_temp(id));
    let busy = job.as_ref().is_some_and(|job| job.get().is_none());
    let setup: Option<Job<Setup>> = ui.data(|d| d.get_temp(setup_id()));
    let runtime = setup.as_ref().and_then(|job| job.get())
        .and_then(|result| result.as_ref().ok()).and_then(|setup| setup.runtime().ok());
    ui.label(muted(p, "Print the OpenCode version in an empty temporary project with Protect host enabled. No login required."));
    let button = TextButton::new(ButtonKind::Secondary, "Test run").enabled(runtime.is_some() && !busy);
    if busy_button(button, busy).show(ui, p).clicked() && let Some(runtime) = runtime {
        let job = microvm::test_run(ui.ctx().clone(), runtime.clone(), cfg.clone());
        ui.data_mut(|d| d.insert_temp(id, job));
    }
    if let Some(result) = job.as_ref().and_then(|job| job.get()) {
        output_card(ui, p, result);
    }
}

fn inventory_id() -> Id {
    Id::unique("microvm/inventory")
}

fn inventory(ui: &Ui, refresh: bool) -> Job<Runtime> {
    let id = inventory_id();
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

#[derive(Default)]
pub(crate) struct InstallView {
    pub unavailable: Option<&'static str>,
    pub running: bool,
    pub terminal: bool,
    pub status: Option<Result<(), String>>,
}

fn setup_id() -> Id {
    Id::unique("microvm/setup")
}

pub(crate) fn refresh_setup(ctx: &egui::Context) {
    let job = microvm::check_setup(ctx.clone());
    ctx.data_mut(|d| {
        d.insert_temp(setup_id(), job);
        d.remove::<Job<Runtime>>(inventory_id());
    });
}

fn status_line(ui: &mut Ui, p: &Palette, icon: Icon, tone: Tone, text: &str) {
    ui.horizontal_top(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui_row(20.0), ui_row(20.0)), egui::Sense::hover());
        super::widgets::paint_icon(ui, icon, rect.center(), ui_row(16.0), tone.color(p));
        let label = ui.add(egui::Label::new(text).wrap());
        label.widget_info(|| WidgetInfo::labeled(Role::Label, ui.is_enabled(), text));
    });
}

fn setup_checks(ui: &mut Ui, p: &Palette, cfg: &Settings, view: &InstallView, action: &mut SettingsAction) {
    let ctx = ui.ctx().clone();
    let mut job: Option<Job<Setup>> = ctx.data(|d| d.get_temp(setup_id()));
    if job.is_none() {
        refresh_setup(&ctx);
        job = ctx.data(|d| d.get_temp(setup_id()));
    }
    let answer = job.as_ref().and_then(|job| job.get());
    setting_row(ui, p, "System checks", "Checks run on this computer.", |ui| {
        if TextButton::new(ButtonKind::Secondary, "Recheck").icon(Icon::RefreshCw)
            .enabled(answer.is_some()).show(ui, p).clicked()
        {
            refresh_setup(&ctx);
        }
    });
    if let Some(status) = &view.status {
        match status {
            Ok(()) => status_line(ui, p, Icon::CircleCheck, Tone::Success, "Install command finished. Review the system checks."),
            Err(error) => status_line(ui, p, Icon::CircleX, Tone::Danger, error),
        }
    }
    if view.running {
        status_line(ui, p, Icon::Info, Tone::Info, "Install running in the terminal.");
    }
    if view.terminal && TextButton::new(ButtonKind::Ghost, "View install terminal").show(ui, p).clicked() {
        action.view_microvm_terminal = true;
    }
    let Some(answer) = answer else {
        loading_row(ui, p, "Checking MicroVM setup");
        return;
    };
    let setup = match answer {
        Ok(setup) => setup,
        Err(error) => {
            status_line(ui, p, Icon::CircleX, Tone::Danger, error);
            return;
        }
    };
    let next = setup.checks.iter().find(|check| matches!(check.status, CheckStatus::Missing | CheckStatus::Failed));
    for check in &setup.checks {
        let (icon, tone, label) = match check.status {
            CheckStatus::Done => (Icon::CircleCheck, Tone::Success, "Done"),
            CheckStatus::Missing => (Icon::TriangleAlert, Tone::Warning, "Missing"),
            CheckStatus::Failed => (Icon::CircleX, Tone::Danger, "Failed"),
            CheckStatus::Unknown => (Icon::Info, Tone::Info, "Unknown"),
        };
        let prefix = if next.is_some_and(|next| next.id == check.id) { "Next step · " } else { "" };
        status_line(ui, p, icon, tone, &format!("{prefix}{} · {label}. {}", check.label, check.detail));
        ui.add_space(4.0);
    }
    if let Ok(runtime) = setup.runtime()
        && let Err(reason) = runtime.policy(cfg)
    {
        status_line(ui, p, Icon::TriangleAlert, Tone::Warning, reason);
    }
    let Some(install) = &setup.install else {
        if setup.checks[0].status == CheckStatus::Missing {
            status_line(ui, p, Icon::Info, Tone::Info, "There is no guided install for this OS and CPU architecture.");
        }
        return;
    };
    ui.add_space(8.0);
    ui.label(muted(p, format!("Install command for {}", install.shell)));
    code_well_frame(&p.on_card()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let code = RichText::new(&install.command).font(ui_mono(12.0)).color(p.foreground);
        ui.add(egui::Label::new(code).wrap().selectable(true));
    });
    let confirmation = ui.make_persistent_id("confirm-smolvm-install");
    let available = view.unavailable.is_none() && !view.running;
    ui.horizontal(|ui| {
        if TextButton::new(ButtonKind::Secondary, "Copy").show(ui, p).clicked() {
            ui.ctx().copy_text(install.command.clone());
        }
        let label = if view.status.is_some() { "Retry" } else { "Install" };
        if TextButton::new(ButtonKind::Primary, label).enabled(available).show(ui, p).clicked() {
            ui.data_mut(|d| d.insert_temp(confirmation, true));
        }
    });
    if let Some(reason) = view.unavailable {
        ui.label(muted(p, reason));
    }
    if ui.data(|d| d.get_temp(confirmation)).unwrap_or(false) {
        if !available {
            ui.data_mut(|d| d.remove::<bool>(confirmation));
            return;
        }
        let answer = confirm_dialog(
            &ctx, p, "microvm/confirm-install", ui_row(440.0), "Run the smolvm install command?",
            |ui| { ui.label("TPUI will open a local terminal and run the displayed command. Enter any sudo password directly in that terminal."); },
            TextButton::new(ButtonKind::Primary, "Run in terminal"),
        );
        if answer.is_some() {
            ui.data_mut(|d| d.remove::<bool>(confirmation));
        }
        if answer == Some(true) {
            action.install_microvm = Some(install.clone());
        }
    }
}

pub(super) fn settings(ui: &mut Ui, p: &Palette, cfg: &mut Settings, view: &InstallView, action: &mut SettingsAction) {
    row_rule(ui, p);
    setup_checks(ui, p, cfg, view, action);
    row_rule(ui, p);
    let detail = "One-shot uses a new machine for each task. Persistent keeps one for the workspace.";
    setting_row(ui, p, "Default session", detail, |ui| {
        if let Some(mode) = segmented_control(ui, p, &[(false, "One-shot"), (true, "Persistent")], cfg.persistent) {
            cfg.persistent = mode;
            action.config_changed = true;
        }
    });
    row_rule(ui, p);
    let detail = "Protect host shares files read-only. Guests can see hidden files.";
    setting_row(ui, p, "Workspace", detail, |ui| {
        if let Some(value) = segmented_control(ui, p, &[(false, "Protect host"), (true, "Read-write")], cfg.writable) {
            cfg.writable = value;
            action.config_changed = true;
        }
    });
    row_rule(ui, p);
    let detail = "Allow gives guests a network with private addresses blocked.";
    setting_row(ui, p, "Network", detail, |ui| {
        if let Some(value) = segmented_control(ui, p, &[(false, "Allow"), (true, "Offline")], cfg.offline) {
            cfg.offline = value;
            action.config_changed = true;
        }
    });
    status_line(
        ui, p, Icon::TriangleAlert, Tone::Warning,
        "With Allow, agents can read hidden workspace files such as .env and send their contents over the network.",
    );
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
    action.config_changed |= image_field(ui, p, cfg);
    ui.add_space(8.0);
    alpine_notice(ui, p);
    if cfg.image == DEFAULT_IMAGE {
        default_image_details(ui, p);
        image_test(ui, p, cfg);
        image_release(ui, p);
    }
    ui.horizontal_wrapped(|ui| {
        guide_button(ui, p, "Login guide", LOGIN_GUIDE);
        guide_button(ui, p, "Optional local build", LOCAL_BUILD);
        guide_button(ui, p, "Setup and isolation limits", GUIDE);
    });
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
    } else if state.composer_microvm.busy() || state.manager_microvm_busy() {
        Some("The machine of a workspace is busy".to_owned())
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
        response = tooltip(response, &state.palette, &format!("Closes the finished job in {folder}"), None);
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
            // Not where "Create and start" was.
            if TextButton::new(ButtonKind::Danger, "Destroy").icon(Icon::Trash).show(ui, p).clicked() {
                panel.confirm_destroy = Some(machine.name().to_owned());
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
fn machine_card(ui: &mut Ui, p: &Palette, cfg: &mut Settings, running: bool) -> bool {
    let mut changed = false;
    card(ui, p, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        fact_row(ui, p, "Workspace", if cfg.writable { "Agents can edit its files" } else { "Read-only" });
        fact_row(ui, p, "Network", if cfg.offline { "Offline" } else { "Allowed, private addresses blocked" });
        fact_row(ui, p, "Image", if cfg.image == DEFAULT_IMAGE { "Default image" } else { &cfg.image });
        let argv = serde_json::from_str::<Vec<String>>(&cfg.harness);
        fact_row(ui, p, "Command", &argv.map_or_else(|_| cfg.harness.clone(), |argv| argv.join(" ")));
        ui.add_space(6.0);
        let id = ui.make_persistent_id("smolvm-limits");
        let mut open = ui.data(|d| d.get_temp(id)).unwrap_or(false);
        let size = cfg.limits.to_string();
        fold_row(ui, p, "Size of new machines", &mut open, |ui| {
            ui.label(muted(p, size));
        });
        ui.data_mut(|d| d.insert_temp(id, open));
        if open {
            ui.add_enabled_ui(!running, |ui| changed |= limits(ui, p, &mut cfg.limits));
        }
    });
    changed
}

fn image_download_error(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    ["fetch image:", "pull image:", "image not found in the registry"]
        .iter().any(|marker| error.contains(marker))
}

fn output_card(ui: &mut Ui, p: &Palette, result: &Result<String, String>) {
    let (tone, status, text) = match result {
        Ok(text) => (Tone::Success, "Completed", text),
        Err(text) if image_download_error(text) => (Tone::Danger, "Image download failed", text),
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
        if status == "Image download failed" {
            guide_button(ui, p, "Optional local build", LOCAL_BUILD);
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
    let available = local_workspace(state) && folder == state.new_agent_folder();
    let cfg = &mut state.config.microvm;
    let mut changed = false;
    let panel = &mut state.microvm;
    let (mut back, mut open_settings, mut refresh_composer) = (false, false, false);
    let return_to_chat = panel.return_to_chat;
    let content = |ui: &mut Ui| {
        let running = panel.busy();
        page_header(ui, p, "MicroVM agent", &home_relative(Path::new(&folder)), |ui| {
            let button = TextButton::new(ButtonKind::Secondary, "Back to chat").icon(Icon::ArrowLeft).enabled(!running);
            back = button.show(ui, p).clicked();
        });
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
                "Tasks run in one machine of this workspace, which stays as it is when you leave."
            } else {
                "Each task runs in a new machine that is gone afterwards."
            },
        ));
        ui.add_space(12.0);
        let check = available.then(|| inventory(ui, false));
        if check.as_ref().is_some_and(|job| job.get().is_none()) {
            loading_row(ui, p, "Checking smolvm");
            return;
        }
        let runtime = check
            .as_ref()
            .ok_or("MicroVMs are disabled or the local workspace has changed.")
            .and_then(|job| resolve(job, cfg));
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
        if cfg.image == DEFAULT_IMAGE {
            default_image_details(ui, p);
            ui.add_space(12.0);
        }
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
                refresh_composer = true;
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
                panel.result = Some(job);
            }
            if let Some(result) = panel.result.as_ref().and_then(|job| job.get()) {
                ui.add_space(12.0);
                output_card(ui, p, result);
            }
        }
        section_gap(ui);
        section_heading(ui, p, "Machine", "Change these in Settings → Experimental.");
        changed |= machine_card(ui, p, cfg, running);
    };
    let response = egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(p.surface0))
        .show(ui, |ui| page(ui, "microvm", PAGE_WIDTH, content));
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
    fn image_field_preserves_custom_value_until_reset_is_clicked() {
        let (ctx, state) = crate::ui::tests::test_ctx_and_state();
        let mut cfg = Settings { image: "registry.example/guest:v1".into(), ..Settings::default() };
        let frame = |events, cfg: &mut Settings| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 400.0))),
                events,
                ..Default::default()
            };
            let mut changed = false;
            let mut out = ctx.run_ui(input, |ui| changed |= image_field(ui, &state.palette, cfg));
            out.textures_delta.clear();
            (changed, out.shapes)
        };
        let (changed, shapes) = frame(vec![], &mut cfg);
        assert!(!changed);
        assert_eq!(cfg.image, "registry.example/guest:v1");
        let pos = shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Reset to default" => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        }).unwrap();
        frame(vec![egui::Event::PointerMoved(pos)], &mut cfg);
        for pressed in [true, false] {
            let (changed, _) = frame(vec![egui::Event::PointerButton {
                pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
            }], &mut cfg);
            assert_eq!(changed, !pressed);
        }
        assert_eq!(cfg.image, DEFAULT_IMAGE);
        let (_, shapes) = frame(vec![], &mut cfg);
        assert!(shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.text() == "Default image"
        )));
    }

    #[test]
    fn settings_warn_about_alpine_and_show_download_recovery() {
        let (ctx, state) = crate::ui::tests::test_ctx_and_state();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 500.0))),
            ..Default::default()
        };
        let error = "Error: agent operation failed: fetch image: image not found in the registry";
        let mut out = ctx.run_ui(input, |ui| {
            alpine_notice(ui, &state.palette);
            output_card(ui, &state.palette, &Err(error.into()));
        });
        out.textures_delta.clear();
        let visible = |label| out.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(text) if text.galley.text().contains(label)
        ));
        assert!(visible("glibc-only programs won't run on Alpine"));
        assert!(visible("Image download failed"));
        assert!(visible("Optional local build"));
        assert!(visible(error));
        assert!(!image_download_error("Pulling image example:1... done.\nGuest exited with status 1"));
    }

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
        let found: Job<Runtime> = Job::default();
        assert!(found.set(Ok(Runtime::fixture())).is_ok());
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
        ctx.run_ui(Default::default(), |ui| assert!(show_panel(ui, &mut state).is_none()))
            .textures_delta
            .clear();
    }
}
