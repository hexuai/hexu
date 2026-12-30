//! The setup step for people who come from Paseo: which daemon runs their agents. It only shows if
//! Paseo left data on this computer.

use super::speech::{Computer, language_of};
use crate::display::{home_relative, plural};
use crate::icons::Icon;
use crate::state::{AppState, ConnectionState};
use crate::theme::{Palette, ui_font, ui_row};
use crate::tp::{self, Local, Trouble};
use crate::ui::settings::{setting_row, setting_row_with};
use crate::ui::widgets::{
    ButtonKind, TextButton, Tone, badge, card, confirm_dialog, copy_button, field_fill, muted, paint_hairline,
    paint_icon, paint_truncated_text, wrapped_galley,
};
use crate::win2k::{self, Edge};
use egui::{CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use fastframe_fonts::Weight;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// Installs next to another Paseo, whose `paseo` command stays.
const INSTALL: &str = "curl -fsSL https://raw.githubusercontent.com/maci0/turbopaseo/main/install.sh | sh";
/// What Paseo keeps its projects and conversations in. Older versions had folders.
const DATA: [&str; 5] = ["paseo.db", "daemon.sqlite", "agents", "projects", "workspaces"];
/// The least memory of a graphics card that speech models run well on.
const CARD_MEMORY: u64 = 3 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Paseo,
    TurboPaseo,
}

impl Choice {
    const fn name(self) -> &'static str {
        match self {
            Self::Paseo => "Paseo",
            Self::TurboPaseo => "TurboPaseo",
        }
    }
}

/// What a worker thread finds out about this computer, one after the other.
#[derive(Default)]
struct Survey {
    /// The folder with the data of Paseo, if there is any.
    home: OnceLock<Option<PathBuf>>,
    graphics: OnceLock<bool>,
    local: OnceLock<Result<Local, Trouble>>,
}

impl Survey {
    fn is_complete(&self) -> bool {
        matches!(self.home.get(), Some(None)) || self.local.get().is_some()
    }
}

type Change = Arc<OnceLock<Result<(), String>>>;

#[derive(Default)]
pub(super) struct Daemon {
    survey: Option<Arc<Survey>>,
    /// Takes the place of `survey` once it is complete.
    next: Option<Arc<Survey>>,
    was_connected: bool,
    /// Whether this window shows a daemon of this computer that is surely not TurboPaseo.
    shows_paseo: bool,
    choice: Option<Choice>,
    was_open: bool,
    /// The daemon to change to once the user agrees.
    asks: Option<Choice>,
    change: Option<(Choice, Change)>,
    error: Option<String>,
    /// Whether the page shows a button that starts the daemon that is chosen.
    has_offer: bool,
}

fn survey(ctx: egui::Context) -> Arc<Survey> {
    let survey = Arc::new(Survey::default());
    if cfg!(test) {
        return survey;
    }
    let found = survey.clone();
    let look = move || {
        let home = crate::places::paseo_home().filter(|home| has_data(home));
        let is_known = home.is_some();
        let _ = found.home.set(home);
        ctx.request_repaint();
        let _ = found.graphics.set(has_graphics_card());
        if is_known {
            let _ = found.local.set(tp::look());
        }
        ctx.request_repaint();
    };
    if let Err(error) = std::thread::Builder::new().name("tpui-setup".into()).spawn(look) {
        log::warn!("cannot look for an earlier Paseo: {error}");
    }
    survey
}

fn has_data(home: &Path) -> bool {
    DATA.iter().any(|name| home.join(name).exists())
}

fn has_graphics_card() -> bool {
    // A Mac shares its memory with the graphics processor.
    if cfg!(target_os = "macos") {
        return cfg!(target_arch = "aarch64");
    }
    #[cfg(windows)]
    let mut sampler = crate::gpu::GpuSampler::new_portable();
    #[cfg(not(windows))]
    let mut sampler = crate::gpu::GpuSampler::new("/proc".into());
    let sample = sampler.sample(&std::collections::HashMap::new(), None);
    sample.gpus.iter().any(|card| card.vram_total.is_some_and(|size| size >= CARD_MEMORY))
}

impl Daemon {
    /// Looks around the first time, and takes note of a change that has ended.
    pub(super) fn poll(&mut self, ctx: &egui::Context, state: &AppState) {
        self.shows_paseo = crate::local_diff::is_local_daemon(&state.daemon_url)
            && matches!(&state.connection, ConnectionState::Connected(info) if info.features.turbopaseo == 0);
        let is_connected = matches!(state.connection, ConnectionState::Connected(_));
        let is_new = is_connected && !self.was_connected;
        self.was_connected = is_connected;
        if self.survey.is_none() {
            self.survey = Some(survey(ctx.clone()));
        }
        let result = self.change.as_ref().and_then(|(_, change)| change.get()).cloned();
        // A daemon that connects now may not have run when this looked.
        if self.next.is_none() && (result.is_some() || is_new && !self.is_changing()) {
            self.next = Some(survey(ctx.clone()));
        }
        let Some(next) = self.next.take_if(|next| next.is_complete()) else { return };
        self.survey = Some(next);
        if let Some(result) = result {
            self.change = None;
            self.error = result.err();
        }
    }

    /// Whether there is something to decide: an earlier Paseo left data, and this window shows the
    /// daemon of this computer. That stays so once the step was open.
    pub(super) fn matters(&self, state: &AppState) -> bool {
        let is_found = self.survey.as_ref().is_some_and(|survey| matches!(survey.home.get(), Some(Some(_))));
        // TurboPaseo leaves the same data, so a new installation of it looks like an earlier Paseo.
        let is_switched = matches!(self.local(), Some(Ok(local)) if local.is_switched);
        let is_empty = state.agents.is_empty() && state.workspaces.is_empty();
        let is_new = self.runs() == Some(Choice::TurboPaseo) && is_empty && !is_switched;
        self.was_open || is_found && !is_new && crate::local_diff::is_local_daemon(&state.daemon_url)
    }

    pub(super) fn is_changing(&self) -> bool {
        self.change.is_some()
    }

    pub(super) const fn has_offer(&self) -> bool {
        self.has_offer
    }

    pub(super) fn question(&self) -> &'static str {
        match self.runs() {
            Some(Choice::TurboPaseo) => "Which daemon runs your agents?",
            _ => "Are you moving from Paseo?",
        }
    }

    fn local(&self) -> Option<&Result<Local, Trouble>> {
        self.survey.as_ref()?.local.get()
    }

    /// The daemon that runs, or `None` if none does or it is not known.
    fn runs(&self) -> Option<Choice> {
        let local = match self.local()? {
            Ok(local) => local,
            // Only `tp` could say more.
            Err(_) => return self.shows_paseo.then_some(Choice::Paseo),
        };
        let choice = if local.report.runs_turbopaseo() { Choice::TurboPaseo } else { Choice::Paseo };
        local.report.pid().map(|_| choice)
    }

    fn chosen(&self) -> Choice {
        self.choice.or(self.runs()).unwrap_or(Choice::Paseo)
    }

    pub(super) fn computer(&self, state: &AppState) -> Computer {
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|name| language_of(&std::env::var(name).ok()?));
        let is_here = crate::local_diff::is_local_daemon(&state.daemon_url);
        let has_card = self.survey.as_ref().and_then(|survey| survey.graphics.get().copied()).unwrap_or(false);
        Computer { language: locale.unwrap_or_else(|| "en".to_owned()), graphics: is_here && has_card }
    }

    /// The choice in a few words, for the last step.
    pub(super) fn summary(&self) -> String {
        if let Some((choice, _)) = &self.change {
            return format!("Changing to {}", choice.name());
        }
        match (self.chosen(), self.runs()) {
            (chosen, Some(runs)) if chosen == runs => format!("{} · Running", chosen.name()),
            (chosen, None) => format!("{} · Not running", chosen.name()),
            (chosen, Some(runs)) => format!("{} · {} still runs", chosen.name(), runs.name()),
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, p: &Palette, state: &AppState) {
        self.was_open = true;
        self.has_offer = false;
        let chosen = self.chosen();
        if let Some(choice) = compare(ui, p, chosen, self.runs()) {
            self.choice = Some(choice);
            self.error = None;
        }
        ui.add_space(8.0);
        ui.label(muted(p, "Measured with Paseo 0.22.4 on Linux. Node.js is still faster at long work that keeps a processor busy."));
        ui.add_space(16.0);
        card(ui, p, |ui| self.show_next(ui, p, state, chosen));
        self.confirm(ui, p, state);
    }

    /// What has to happen for the daemon that is `chosen` to run.
    fn show_next(&mut self, ui: &mut Ui, p: &Palette, state: &AppState, chosen: Choice) {
        if let Some((choice, _)) = &self.change {
            let title = format!("Changing to {}", choice.name());
            setting_row(ui, p, &title, "The daemon saves its state and starts again. This can take a minute or two.", |ui| {
                ui.add_enabled_ui(false, |ui| TextButton::new(ButtonKind::Secondary, "Changing").busy().show(ui, p));
            });
            return;
        }
        let local = match self.local() {
            None => {
                setting_row(ui, p, "Looking at this computer", "Checking which daemon runs.", |_| {});
                return;
            }
            Some(Err(trouble)) => Err(trouble.clone()),
            Some(Ok(local)) => Ok(local.clone()),
        };
        let runs = self.runs();
        if runs == Some(chosen) {
            let facts = local.map_or_else(|_| "This window is connected to it.".to_owned(), |local| {
                let mut facts = local.report.pid().map(|pid| format!("PID {pid}")).into_iter().collect::<Vec<_>>();
                facts.extend(local.report.daemon.as_ref().and_then(|daemon| daemon.listen.clone()));
                facts.extend(local.service);
                facts.join(" · ")
            });
            setting_row(ui, p, &format!("{} runs on this computer", chosen.name()), &facts, |ui| {
                badge(ui, p, Tone::Success, "Running");
            });
            return;
        }
        match chosen {
            Choice::Paseo => self.show_way_back(ui, p, local.ok().as_ref()),
            Choice::TurboPaseo => self.show_way_over(ui, p, state, local),
        }
    }

    fn show_way_back(&mut self, ui: &mut Ui, p: &Palette, local: Option<&Local>) {
        if local.is_none_or(|local| local.report.pid().is_none()) {
            setting_row(ui, p, "No daemon runs", "Start Paseo the way you did before. This window connects by itself.", |ui| {
                self.look_again(ui, p);
            });
            return;
        }
        if let Some(unit) = local.filter(|local| local.is_switched).and_then(|local| local.service.as_deref()) {
            self.offer(ui, p, Choice::Paseo, &format!("{unit} runs its earlier daemon again."));
            return;
        }
        setting_row(ui, p, "TurboPaseo runs now", "Stop it with this command, then start Paseo the way you did before.", |ui| {
            self.look_again(ui, p);
        });
        if let Some(local) = local {
            command(ui, p, &tp::typed(&local.report, "stop"));
        }
    }

    fn show_way_over(&mut self, ui: &mut Ui, p: &Palette, state: &AppState, local: Result<Local, Trouble>) {
        let local = match local {
            Err(Trouble::Missing) => {
                let how = "Run this command in a terminal. It installs next to your Paseo and changes nothing else yet.";
                setting_row(ui, p, "TurboPaseo is not installed", how, |ui| self.look_again(ui, p));
                command(ui, p, INSTALL);
                return;
            }
            Err(Trouble::Failed(error)) => {
                setting_row_with(ui, p, ("Could not check this computer", &error, p.status_danger), |ui| {
                    self.look_again(ui, p);
                });
                return;
            }
            Ok(local) => local,
        };
        if !local.report.has_release() {
            setting_row(ui, p, "The daemon is not installed", "Run this command in a terminal to download it.", |ui| {
                self.look_again(ui, p);
            });
            command(ui, p, &tp::typed(&local.report, "install"));
            return;
        }
        if matches!(&state.connection, ConnectionState::Connected(info) if info.desktop_managed) {
            let how = "Quit the app, or it starts its own daemon again. Then check again.";
            setting_row(ui, p, "The Paseo app runs this daemon", how, |ui| self.look_again(ui, p));
            return;
        }
        let detail = match &local.service {
            Some(unit) => format!("{unit} runs TurboPaseo from then on. If that fails, it goes back to its earlier daemon."),
            None if local.report.pid().is_none() => "No daemon runs now. TurboPaseo starts with your projects and conversations.".to_owned(),
            None => "TurboPaseo takes over with your projects and conversations.".to_owned(),
        };
        self.offer(ui, p, Choice::TurboPaseo, &detail);
    }

    /// A row that changes to `choice` with a click.
    fn offer(&mut self, ui: &mut Ui, p: &Palette, choice: Choice, detail: &str) {
        self.has_offer = true;
        let is_start = matches!(self.local(), Some(Ok(local)) if local.report.pid().is_none());
        let (title, label) = match (choice, is_start) {
            (_, true) => (format!("Start {}", choice.name()), "Start"),
            (Choice::Paseo, false) => ("Go back to Paseo".to_owned(), "Go back"),
            (Choice::TurboPaseo, false) => ("Change to TurboPaseo".to_owned(), "Change"),
        };
        let error = self.error.clone().map(|error| format!("{}.", error.trim_end_matches('.')));
        let (detail, color) = error.as_deref().map_or((detail, p.foreground_muted), |error| (error, p.status_danger));
        let label = if error.is_some() { "Try again" } else { label };
        setting_row_with(ui, p, (&title, detail, color), |ui| {
            if TextButton::new(ButtonKind::Primary, label).show(ui, p).clicked() {
                self.error = None;
                if is_start {
                    self.start(ui.ctx(), choice);
                } else {
                    self.asks = Some(choice);
                }
            }
        });
    }

    fn look_again(&mut self, ui: &mut Ui, p: &Palette) {
        if TextButton::new(ButtonKind::Secondary, "Check again").show(ui, p).clicked() {
            self.next = None;
            let before = self.survey.take();
            let next = survey(ui.ctx().clone());
            // The step stays while its answer is on the way.
            if let Some(home) = before.and_then(|survey| survey.home.get().cloned()) {
                let _ = next.home.set(home);
            }
            self.survey = Some(next);
        }
    }

    fn confirm(&mut self, ui: &Ui, p: &Palette, state: &AppState) {
        let Some(choice) = self.asks else { return };
        let title = format!("Change to {}?", choice.name());
        let working = state.agents.values().filter(|agent| !agent.snapshot.is_finished()).count();
        let content = |ui: &mut Ui| {
            ui.label(muted(p, "The daemon stops and another one starts. Projects, conversations and settings stay."));
            if working > 0 {
                ui.add_space(4.0);
                let verb = if working == 1 { "is" } else { "are" };
                let text = format!("{} {verb} working and will be stopped.", plural(working, "agent"));
                ui.label(egui::RichText::new(text).font(ui_font(Weight::Regular, 13.0)).color(p.status_warning));
            }
        };
        let button = TextButton::new(ButtonKind::Primary, "Change");
        match confirm_dialog(ui.ctx(), p, "setup_daemon", 420.0, &title, content, button) {
            Some(true) => {
                self.asks = None;
                self.start(ui.ctx(), choice);
            }
            Some(false) => self.asks = None,
            None => {}
        }
    }

    fn start(&mut self, ctx: &egui::Context, choice: Choice) {
        let Some(Ok(local)) = self.local() else { return };
        let (local, change, ctx) = (local.clone(), Change::default(), ctx.clone());
        self.next = None;
        self.change = Some((choice, change.clone()));
        if cfg!(test) {
            return;
        }
        let result = change.clone();
        let work = move || {
            let _ = result.set(match (choice, &local.service) {
                (Choice::TurboPaseo, _) => tp::switch(&local),
                (Choice::Paseo, Some(unit)) => tp::go_back(unit),
                (Choice::Paseo, None) => Err("Start Paseo the way you did before".to_owned()),
            });
            ctx.request_repaint();
        };
        if let Err(error) = std::thread::Builder::new().name("tpui-daemon-change".into()).spawn(work) {
            let _ = change.set(Err(error.to_string()));
        }
    }
}

/// The folder that both daemons use, as in a sentence.
pub(super) fn data_folder() -> String {
    crate::places::paseo_home().map_or_else(|| "~/.paseo".to_owned(), |home| home_relative(&home))
}

/// A command to run in a terminal, with a button that copies it.
fn command(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add_space(12.0);
    let width = ui.available_width();
    let galley = wrapped_galley(ui, text, crate::theme::ui_mono(12.0), p.foreground, width - 52.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, (galley.size().y + 16.0).round()), Sense::hover());
    ui.painter().rect(rect, 6, field_fill(p), Stroke::new(1.0, p.border), StrokeKind::Inside);
    ui.painter().galley(rect.min + Vec2::new(12.0, 8.0), galley, p.foreground);
    let button = Rect::from_center_size(Pos2::new(rect.right() - 20.0, rect.center().y), Vec2::splat(24.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(button), |ui| copy_button(ui, p, "Copy the command", text));
}

struct Fact {
    name: &'static str,
    paseo: &'static str,
    turbopaseo: &'static str,
    /// The one that does better, if one does.
    better: Option<Choice>,
}

/// Figures from docs/performance/performance-runtime.md, limits from the README.
const FACTS: [Fact; 7] = {
    const fn fact(name: &'static str, paseo: &'static str, turbopaseo: &'static str, better: Option<Choice>) -> Fact {
        Fact { name, paseo, turbopaseo, better }
    }
    [
        fact("Runs on", "Node.js", "Native code", None),
        fact("Memory when idle", "474 MB", "145 MB", Some(Choice::TurboPaseo)),
        fact("Start time", "5.8 s", "1.2 s", Some(Choice::TurboPaseo)),
        fact("Listing your agents", "169 ms", "25 ms", Some(Choice::TurboPaseo)),
        fact("Limits for agents", "None", "Memory and CPU", Some(Choice::TurboPaseo)),
        fact("Plugins with server code", "Work right away", "Need clang", Some(Choice::Paseo)),
        fact("Maturity", "Stable", "Experimental", Some(Choice::Paseo)),
    ]
};

/// Both daemons side by side, with their names as the choice. Returns the one that was clicked.
fn compare(ui: &mut Ui, p: &Palette, chosen: Choice, runs: Option<Choice>) -> Option<Choice> {
    let head = ui_row(56.0);
    let row = ui_row(32.0);
    let size = Vec2::new(ui.available_width(), head + row * FACTS.len() as f32 + 6.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let share = if rect.width() < 460.0 { 0.34 } else { 0.31 };
    let column = (rect.width() * share).floor();
    let columns = [(Choice::Paseo, 2.0), (Choice::TurboPaseo, 1.0)]
        .map(|(choice, from_right)| (choice, rect.with_min_x(rect.right() - column * from_right).with_max_x(rect.right() - column * (from_right - 1.0))));
    let painter = ui.painter().clone();
    painter.rect(rect, 8, p.surface1, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let font = |weight| ui_font(weight, 13.0);
    let pad = 14.0;
    let mut clicked = None;
    for (choice, area) in columns {
        let is_chosen = choice == chosen;
        let button = Rect::from_min_size(area.min, Vec2::new(area.width(), head)).shrink(6.0);
        let resp = ui.interact(button, ui.scope_id().with(("daemon", choice.name())), Sense::click());
        if is_chosen {
            let radius = CornerRadius::same(7);
            painter.rect_filled(area.shrink2(Vec2::new(4.0, 4.0)), radius, p.accent.gamma_multiply(if p.dark { 0.12 } else { 0.07 }));
        }
        let stroke = if is_chosen {
            Stroke::new(2.0, p.accent_bright)
        } else if resp.hovered() || resp.has_focus() {
            Stroke::new(1.0, p.border_focus)
        } else {
            Stroke::new(1.0, p.border_accent)
        };
        if p.win2k {
            let edge = if is_chosen { Edge::Pressed } else { Edge::Raised };
            win2k::paint_bevel(&painter, button, win2k::FACE, edge);
            if resp.has_focus() {
                win2k::paint_focus(&painter, button.shrink(4.0), p.foreground);
            }
        } else {
            painter.rect(button, 6, if is_chosen { p.surface2 } else { p.surface1 }, stroke, StrokeKind::Inside);
        }
        let is_running = runs == Some(choice);
        let middle = button.center().y;
        let name_y = if is_running { middle - ui_row(8.0) } else { middle };
        let left = area.left() + pad;
        let room = button.right() - left - if is_chosen { 28.0 } else { 8.0 };
        paint_truncated_text(&painter, left, name_y, room, choice.name(), font(Weight::SemiBold), p.foreground);
        if is_running {
            let y = middle + ui_row(9.0);
            painter.circle_filled(Pos2::new(left + 3.0, y), 3.0, p.dot_success);
            paint_truncated_text(&painter, left + 11.0, y, room - 11.0, "Running", ui_font(Weight::Regular, 11.0), p.foreground_muted);
        }
        if is_chosen {
            paint_icon(ui, Icon::Check, Pos2::new(button.right() - 15.0, name_y), 14.0, p.accent_text());
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), is_chosen, choice.name()));
        if resp.clicked() && !is_chosen {
            clicked = Some(choice);
        }
    }
    let names = columns[0].1.left() - rect.left();
    for (index, fact) in FACTS.iter().enumerate() {
        let top = rect.top() + head + row * index as f32;
        let cy = top + row * 0.5;
        paint_hairline(ui, p, Rect::from_min_size(Pos2::new(rect.left() + 1.0, top), Vec2::new(rect.width() - 2.0, 1.0)));
        paint_truncated_text(&painter, rect.left() + 16.0, cy, names - 24.0, fact.name, font(Weight::Regular), p.foreground_muted);
        for ((choice, area), text) in columns.into_iter().zip([fact.paseo, fact.turbopaseo]) {
            let is_better = fact.better.is_none_or(|better| better == choice);
            let (weight, color) = if is_better { (Weight::Medium, p.foreground) } else { (Weight::Regular, p.foreground_muted) };
            paint_truncated_text(&painter, area.left() + pad, cy, area.width() - pad - 8.0, text, font(weight), color);
        }
    }
    let words = || FACTS.map(|fact| format!("{}: Paseo {}, TurboPaseo {}", fact.name, fact.paseo, fact.turbopaseo)).join(". ");
    let table = ui.interact(rect.with_min_y(rect.top() + head), ui.scope_id().with("facts"), Sense::hover());
    table.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, words()));
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tp::Report;

    /// The step on a computer with data of Paseo, where TurboPaseo runs.
    fn with_turbopaseo(is_switched: bool) -> Daemon {
        let report = Report {
            prefix: "/home/me/.local".into(),
            executable: Some("/home/me/.local/opt/turbopaseo/v1/tp".into()),
            daemon: Some(tp::Daemon { pid: Some(7), listen: None }),
            ..Default::default()
        };
        let survey = Survey::default();
        let _ = survey.home.set(Some("/home/me/.paseo".into()));
        let _ = survey.local.set(Ok(Local { report, service: Some("paseo.service".into()), is_switched }));
        Daemon { survey: Some(Arc::new(survey)), ..Default::default() }
    }

    #[test]
    fn a_new_installation_is_not_asked_about_paseo() {
        let (_ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        state.daemon_url = "ws://127.0.0.1:6767/ws".into();
        state.agents.clear();
        state.workspaces.clear();
        let mut daemon = with_turbopaseo(false);
        assert_eq!(daemon.runs(), Some(Choice::TurboPaseo));
        assert!(!daemon.matters(&state));
        daemon.was_open = true;
        assert!(daemon.matters(&state), "the step went away after a change");
        assert!(with_turbopaseo(true).matters(&state), "there is no way back to Paseo");
    }

    #[test]
    fn a_change_ends_when_the_daemon_after_it_is_known() {
        let (ctx, mut state) = crate::ui::tests::test_ctx_and_state();
        state.daemon_url = "ws://127.0.0.1:6767/ws".into();
        let mut daemon = with_turbopaseo(true);
        let change = Change::default();
        daemon.change = Some((Choice::Paseo, change.clone()));
        daemon.poll(&ctx, &state);
        assert!(daemon.is_changing() && daemon.next.is_none());
        change.set(Err("The port is in use".into())).unwrap();
        daemon.poll(&ctx, &state);
        assert!(daemon.is_changing(), "the page would name the daemon that ran before");
        daemon.next = with_turbopaseo(false).survey;
        daemon.poll(&ctx, &state);
        assert!(!daemon.is_changing() && daemon.next.is_none());
        assert_eq!(daemon.error.as_deref(), Some("The port is in use"));
        assert!(!daemon.local().unwrap().as_ref().unwrap().is_switched);
    }
}
