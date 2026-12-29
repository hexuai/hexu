mod daemon;
mod preview;
mod speech;

use self::preview::Scene;
use super::settings::{row_rule, section_heading, setting_row, setting_row_with, theme_card};
use super::widgets::{
    ButtonKind, TextButton, card, muted, page_column, page_shifted, segmented_control, toggle_switch,
};
use crate::config::{AlertMode, AppConfig, DensityPreset, SendShortcut};
use crate::flow;
use crate::state::{ActiveView, AppState, ConnectionState};
use crate::theme::{Palette, ThemeKind, ui_row};
use egui::{Pos2, Rect, Ui, Vec2};

pub(crate) struct Wizard {
    step: Step,
    draft: AppConfig,
    /// Whether the dictation step shows all settings.
    advanced: bool,
    import: bool,
    editing: bool,
    daemon: daemon::Daemon,
    /// What the preview shows of the layout: the part that the pointer was last on the options of.
    scene: Scene,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Start,
    /// Only for those who come from Paseo.
    Daemon,
    Layout,
    Messages,
    Dictation,
    Sessions,
    Review,
}

impl Step {
    const ALL: [Self; 7] =
        [Self::Start, Self::Daemon, Self::Layout, Self::Messages, Self::Dictation, Self::Sessions, Self::Review];

    const fn id(self) -> &'static str {
        match self {
            Self::Start => "setup-start",
            Self::Daemon => "setup-daemon",
            Self::Layout => "setup-layout",
            Self::Messages => "setup-chat",
            Self::Dictation => "setup-voice",
            Self::Sessions => "setup-sessions",
            Self::Review => "setup-review",
        }
    }

    /// The title and what the step is about.
    fn text(self, daemon: &daemon::Daemon) -> (&'static str, String) {
        let (title, hint) = match self {
            Self::Start => {
                ("Welcome to TurboPaseo", "How do you work? Pick a starting point or continue with your current settings.")
            }
            Self::Daemon => {
                let folder = daemon::data_folder();
                let hint = format!(
                    "Your projects and conversations are in {folder}. Either daemon works with them, and you can change back."
                );
                return (daemon.question(), hint);
            }
            Self::Layout => {
                ("Make room for your work", "Choose a theme and decide what stays visible beside your conversation.")
            }
            Self::Messages => {
                ("Messages and interruptions", "Choose how to send a prompt and when agents can interrupt you.")
            }
            Self::Dictation => (
                "Speak your prompts",
                "Dictation turns speech into editable text. You can keep typing and set this up later in Settings → Voice.",
            ),
            Self::Sessions => (
                "Bring in past conversations?",
                "Continue sessions you started in a terminal or another app. You decide which sessions to import from the list.",
            ),
            Self::Review => (
                "Review your workspace",
                "Finish saves your desktop preferences. You can run setup again from Settings.",
            ),
        };
        (title, hint.to_owned())
    }
}

/// The width of the column that the steps are in.
const COLUMN: f32 = 680.0;
/// The room between the column and the preview, and to the edge of the window.
const GAP: f32 = 24.0;

/// The options with the preview on their right.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Beside {
    /// The width of the options.
    column: f32,
    preview: f32,
    /// How far the options move to the left so that both are in the middle of the window.
    shift: f32,
}

/// `None` where the preview has to be above the options in a window `avail` wide.
fn beside(avail: f32) -> Option<Beside> {
    let room = (avail - 3.0 * GAP).floor();
    // Less cuts names in the preview.
    let preview = (room - COLUMN).clamp(470.0, 520.0);
    let column = (room - preview).min(COLUMN);
    (column >= 600.0).then(|| Beside { column, preview, shift: ((preview + GAP) * 0.5).round() })
}

/// Opens the wizard with the settings as they are.
pub(super) fn open(state: &mut AppState) {
    state.setup = Some(Box::new(Wizard::new(&state.config)));
}

impl Wizard {
    pub(crate) fn new(config: &AppConfig) -> Self {
        Self {
            step: Step::Start,
            draft: config.clone(),
            advanced: false,
            import: false,
            editing: false,
            daemon: daemon::Daemon::default(),
            scene: Scene::Conversation,
        }
    }

    /// The steps that apply here, in their order.
    fn steps(&self, state: &AppState) -> Vec<Step> {
        let has_daemon = self.step == Step::Daemon || self.daemon.matters(state);
        Step::ALL.into_iter().filter(|step| *step != Step::Daemon || has_daemon).collect()
    }

    /// The colors of the theme that is chosen.
    fn palette(&self, ctx: &egui::Context, state: &AppState) -> Palette {
        let d = &self.draft;
        if d.active_plugin_theme.is_some() || d.theme == state.config.theme && state.config.active_plugin_theme.is_none() {
            return state.palette;
        }
        Palette::for_theme_resolved(d.theme, ctx.system_theme() != Some(egui::Theme::Light))
    }

    fn preset(&mut self, parallel: bool) {
        let d = &mut self.draft;
        d.sidebar_show_agents = parallel;
        d.list_subagents = parallel;
        d.show_cpu_use = parallel;
        d.show_overview = parallel;
        d.density = if parallel {
            DensityPreset::Compact
        } else {
            DensityPreset::Comfortable
        };
        d.set_alert_mode(if parallel {
            AlertMode::Standard
        } else {
            AlertMode::NeedsInput
        });
    }

    fn finish(&self, ui: &Ui, state: &mut AppState) {
        let d = &self.draft;
        let c = &mut state.config;
        c.density = d.density;
        c.sidebar_show_agents = d.sidebar_show_agents;
        c.list_subagents = d.list_subagents;
        c.show_cpu_use = d.show_cpu_use;
        c.show_overview = d.show_overview;
        c.animate_interface = d.animate_interface;
        c.animate_home = d.animate_home;
        c.auto_expand_reasoning = d.auto_expand_reasoning;
        c.send_shortcut = d.send_shortcut;
        c.set_alert_mode(d.alert_mode());
        if c.theme != d.theme || c.active_plugin_theme != d.active_plugin_theme {
            state.set_theme(ui.ctx(), d.theme);
        }
        state.rebuild_sorted_agents();
        state.rebuild_sorted_workspaces();
        state.sidebar_tree.mark_dirty();
        if self.import && state.config.builtin_plugin_uis.enabled {
            state.config.builtin_plugin_uis.import_sessions = true;
            state.config.import_temporary = d.import_temporary;
            state.open_view(ActiveView::ImportSessions);
        } else if !matches!(state.connection, ConnectionState::Connected(_)) {
            super::settings::open_connection_section();
            state.open_view(ActiveView::Settings);
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, state: &mut AppState) -> bool {
        self.daemon.poll(ui.ctx(), state);
        let palette = state.palette;
        let p = &palette;
        let mut close = false;
        let step = self.step;
        let steps = self.steps(state);
        let index = steps.iter().position(|at| *at == step).unwrap_or(0);
        let (title, hint) = step.text(&self.daemon);
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0, p.surface0);
        let scene = match step {
            Step::Layout => Some(self.scene),
            Step::Messages => Some(Scene::Messages),
            _ => None,
        };
        let place = scene.and_then(|_| beside(area.width()));
        let shift = flow::toward(egui::Id::unique("setup_shift"), place.map_or(0.0, |place| place.shift), 0.5).round();
        let column = place.map_or(COLUMN, |place| place.column);
        let mut top = area.top();
        page_shifted(ui, step.id(), column, shift, |ui| {
            ui.add_space(12.0);
            ui.label(muted(p, format!("TurboPaseo   /   Setup     {} of {}", index + 1, steps.len())));
            ui.add_space(8.0);
            paint_progress(ui, p, index, steps.len());
            ui.add_space(24.0);
            if step == Step::Start && !crate::motion::is_calm() && ui.ctx().content_rect().height() >= 700.0 {
                self.show_hero(ui, p);
            }
            section_heading(ui, p, title, &hint);
            top = ui.cursor().top();
            if let Some(scene) = scene.filter(|_| place.is_none()) {
                let size = Vec2::new(ui.available_width(), ui_row(preview::HEIGHT_ABOVE));
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                preview::show(ui, p, &self.palette(ui.ctx(), state), &self.draft, scene, rect);
                ui.add_space(14.0);
            }
            ui.push_id(step.id(), |ui| match step {
                Step::Start => self.start(ui, p, &steps),
                Step::Daemon => self.daemon.show(ui, p, state),
                Step::Layout => {
                    theme(ui, p, &mut self.draft, state);
                    layout(ui, p, &mut self.draft, &mut self.scene);
                }
                Step::Messages => messages(ui, p, &mut self.draft),
                Step::Dictation => {
                    let computer = self.daemon.computer(state);
                    speech::show(ui, p, state, &computer, &mut self.advanced);
                }
                Step::Sessions => self.sessions(ui, p, state),
                Step::Review => self.review(ui, p, state, &steps),
            });
            ui.add_space(22.0);
            close = self.buttons(ui, p, state, &steps, index);
        });
        if let (Some(scene), Some(place)) = (scene, place) {
            let left = area.left() + ((area.width() - page_column(area.width(), column)) * 0.5).floor() - shift + column + GAP;
            // It stays in view while the options scroll.
            let at = Pos2::new(left, top.max(area.top() + GAP));
            let rect = Rect::from_min_size(at, Vec2::new(place.preview, ui_row(preview::HEIGHT)));
            preview::show(ui, p, &self.palette(ui.ctx(), state), &self.draft, scene, rect);
        }
        if close {
            state.config.setup_pending = false;
            state.config.save();
            state.changes.everything();
        }
        if close || self.step != step {
            ui.ctx().request_repaint();
        }
        close
    }

    fn show_hero(&self, ui: &mut Ui, p: &Palette) {
        let (hero, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 176.0), egui::Sense::hover());
        if ui.is_rect_visible(hero) {
            let animate = crate::motion::is_on() && self.draft.animate_home && self.draft.animate_interface;
            super::home::show_hero(ui, p, hero, hero.center(), animate);
        }
        ui.add_space(16.0);
    }

    fn start(&mut self, ui: &mut Ui, p: &Palette, steps: &[Step]) {
        card(ui, p, |ui| {
            for (parallel, name, detail, label) in [
                (
                    false,
                    "One task at a time",
                    "Comfortable spacing, a quiet sidebar and alerts only when you’re needed.",
                    "Focus",
                ),
                (
                    true,
                    "Several agents at once",
                    "Compact rows, agents and subagents, CPU activity, overview and standard alerts.",
                    "Multi-agent",
                ),
            ] {
                if parallel {
                    row_rule(ui, p);
                }
                setting_row(ui, p, name, detail, |ui| {
                    if TextButton::new(ButtonKind::Secondary, label).show(ui, p).clicked() {
                        self.preset(parallel);
                        self.step = steps[1];
                    }
                });
            }
        });
        ui.add_space(16.0);
        ui.label(muted(p, "You can adjust each choice before saving. Setup won’t change agent permissions."));
    }

    /// The buttons below a step. Returns whether the wizard closes.
    fn buttons(&mut self, ui: &mut Ui, p: &Palette, state: &mut AppState, steps: &[Step], index: usize) -> bool {
        let mut close = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let is_first = index == 0;
            let back = !is_first && !self.editing;
            if back && TextButton::new(ButtonKind::Secondary, "Back").show(ui, p).clicked() {
                self.step = steps[index - 1];
            }
            let last = index + 1 == steps.len();
            let next = if last {
                "Finish"
            } else if is_first {
                "Customize"
            } else if index + 2 == steps.len() || self.editing {
                "Review"
            } else {
                "Continue"
            };
            // An error of the daemon must not go unseen.
            let can_close = !self.daemon.is_changing();
            // A page has one primary button.
            let is_secondary = self.step == Step::Daemon && self.daemon.has_offer();
            let kind = if is_secondary { ButtonKind::Secondary } else { ButtonKind::Primary };
            let resp = ui.add_enabled_ui(!last || can_close, |ui| TextButton::new(kind, next).show(ui, p));
            if resp.inner.clicked() || (resp.inner.enabled() && !is_secondary && takes_enter(ui.ctx())) {
                if last {
                    self.finish(ui, state);
                    close = true;
                } else if self.editing {
                    self.step = Step::Review;
                    self.editing = false;
                } else {
                    self.step = steps[index + 1];
                }
            }
            let skip = if is_first { "Skip setup" } else { "Discard desktop changes" };
            let resp = ui.add_enabled_ui(can_close, |ui| TextButton::new(ButtonKind::Ghost, skip).show(ui, p));
            close |= resp.inner.clicked();
        });
        close
    }

    fn sessions(&mut self, ui: &mut Ui, p: &Palette, state: &AppState) {
        if !state.config.builtin_plugin_uis.enabled {
            ui.label(muted(p, "Built-in pages are disabled. Enable them in Settings → Plugins to use Import sessions."));
            return;
        }
        card(ui, p, |ui| {
            setting_row(
                ui,
                p,
                "After setup",
                "Choose sessions now, or start fresh and import later.",
                |ui| {
                    if let Some(choice) = segmented_control(
                        ui,
                        p,
                        &[(false, "Start fresh"), (true, "Choose sessions")],
                        self.import,
                    ) {
                        self.import = choice;
                    }
                },
            );
            if self.import {
                toggle(
                    ui,
                    p,
                    "Include temporary folders",
                    "Also show sessions from temporary projects, scripts and tests.",
                    &mut self.draft.import_temporary,
                );
            }
        });
        ui.add_space(16.0);
        if self.import {
            if !state.config.builtin_plugin_uis.import_sessions {
                ui.label(muted(p, "Finish will enable the Import sessions page."));
            }
            let source = match &state.connection {
                ConnectionState::Connected(info) if !info.hostname.is_empty() =>
                    format!("The session picker will search enabled providers on {}.", info.hostname),
                ConnectionState::Connected(_) => "The session picker will search enabled providers on the connected daemon.".into(),
                _ => "Connect to the daemon on the computer where you used your agents to see its sessions.".into(),
            };
            ui.label(muted(p, source));
            ui.label(muted(p, "On Windows, start the daemon from the PowerShell or MSYS shell where your agents work. Check Settings → Agents if a provider is missing."));
        } else {
            ui.label(muted(p, "Your existing conversations stay where they are. To bring them in later, open Tools → Import sessions."));
        }
    }

    fn review(&mut self, ui: &mut Ui, p: &Palette, state: &AppState, steps: &[Step]) {
        let d = &self.draft;
        let mut visible = vec![];
        for (on, label) in [
            (d.sidebar_show_agents, "Agents"),
            (d.sidebar_show_agents && d.list_subagents, "Subagents"),
            (d.show_cpu_use, "CPU activity"),
            (d.show_overview, "Overview"),
        ] {
            if on {
                visible.push(label);
            }
        }
        let speech = if !state.features().speech_settings {
            "Unavailable on this connection".into()
        } else if let Some(features) = state
            .daemon_config
            .as_ref()
            .and_then(|c| c.features.as_ref())
        {
            let site = &features.dictation;
            if !site.enabled {
                "Off".into()
            } else if site.stt.provider == "local" {
                super::voice_settings::local_model(&state.voice_models.models, &site.stt).map_or_else(
                    || "Local · Check model in Settings → Voice".into(),
                    |m| format!("{} · {}", m.label, m.status.replace('_', " ")),
                )
            } else {
                site.stt.provider.clone()
            }
        } else {
            "Waiting for daemon settings".into()
        };
        let mut is_first = true;
        card(ui, p, |ui| {
            for (step, name, value) in [
                (Step::Daemon, "Daemon", self.daemon.summary()),
                (
                    Step::Layout,
                    "Appearance",
                    format!(
                        "{} · {} · Motion {}",
                        d.active_plugin_theme.as_deref().unwrap_or(d.theme.name()),
                        d.density.label(),
                        on_off(d.animate_interface)
                    ),
                ),
                (
                    Step::Layout,
                    "Workspace",
                    if visible.is_empty() {
                        "Conversation only".into()
                    } else {
                        visible.join(" · ")
                    },
                ),
                (
                    Step::Messages,
                    "Messages",
                    format!(
                        "{} to send · Auto-expand reasoning {} · Alerts {}",
                        d.send_shortcut.label(),
                        on_off(d.auto_expand_reasoning),
                        d.alert_mode().label()
                    ),
                ),
                (Step::Dictation, "Dictation", speech),
                (
                    Step::Sessions,
                    "Past conversations",
                    if !self.import {
                        "Start fresh"
                    } else if d.import_temporary {
                        "Choose sessions, including temporary folders"
                    } else {
                        "Choose sessions, excluding temporary folders"
                    }
                    .into(),
                ),
            ] {
                if !steps.contains(&step) {
                    continue;
                }
                if !std::mem::take(&mut is_first) {
                    row_rule(ui, p);
                }
                setting_row(ui, p, name, &value, |ui| {
                    if TextButton::new(ButtonKind::Secondary, "Edit")
                        .show(ui, p)
                        .clicked()
                    {
                        self.step = step;
                        self.editing = true;
                    }
                });
            }
        });
        ui.add_space(16.0);
        ui.label(muted(
            p,
            if self.import {
                "Finish opens the session picker. You decide which sessions to import."
            } else if matches!(state.connection, ConnectionState::Connected(_)) {
                "Next, open a workspace and start a conversation."
            } else {
                "Offline · Finish to open Settings → Connection."
            },
        ));
    }
}

/// Whether Enter was pressed for the page itself, and not for a control, a menu or a question.
fn takes_enter(ctx: &egui::Context) -> bool {
    let is_free = ctx.memory(|m| m.focused().is_none() && m.top_modal_layer().is_none());
    // A key held down must not go through every page.
    let pressed = |e: &egui::Event| {
        matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, repeat: false, modifiers, .. } if modifiers.is_none())
    };
    is_free && !egui::Popup::is_any_open(ctx) && ctx.input(|i| i.events.iter().any(pressed))
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// A bar for each step, colored up to the one that shows.
fn paint_progress(ui: &mut Ui, p: &Palette, index: usize, count: usize) {
    let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), egui::Sense::hover());
    let left = |i: usize| (i as f32 * (bar.width() + 5.0) / count as f32).round();
    for i in 0..count {
        let size = Vec2::new(left(i + 1) - left(i) - 5.0, 4.0);
        let part = Rect::from_min_size(bar.min + Vec2::new(left(i), 0.0), size);
        ui.painter().rect_filled(part, 2, if i <= index { p.accent } else { p.surface3 });
    }
}

fn theme(ui: &mut Ui, p: &Palette, d: &mut AppConfig, state: &AppState) {
    let light = Palette::for_theme(ThemeKind::Light);
    let dark = Palette::for_theme(ThemeKind::PaseoDark);
    let pair = [light, dark];
    let mut themes = vec![
        (ThemeKind::Auto, None, &pair[..]),
        (ThemeKind::Light, None, &pair[..1]),
        (ThemeKind::PaseoDark, None, &pair[1..]),
    ];
    // Another theme is only there if the window has it already.
    let own = (state.config.theme, state.config.active_plugin_theme.clone());
    if own.1.is_some() || themes.iter().all(|(kind, ..)| *kind != own.0) {
        themes.push((own.0, own.1, std::slice::from_ref(&state.palette)));
    }
    let count = themes.len() as f32;
    let width = ((ui.available_width() - 8.0 * (count - 1.0)) / count).floor();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (kind, plugin, colors) in themes {
            let name = if plugin.is_some() { "Plugin theme" } else { kind.name() };
            let selected = d.active_plugin_theme == plugin && (plugin.is_some() || d.theme == kind);
            if theme_card(ui, name, colors, selected, width, p).clicked() {
                (d.theme, d.active_plugin_theme) = (kind, plugin);
            }
        }
    });
    ui.add_space(14.0);
}

fn layout(ui: &mut Ui, p: &Palette, d: &mut AppConfig, scene: &mut Scene) {
    let had_home_animation = d.animate_home;
    let mut is_about_home = false;
    let options = card(ui, p, |ui| {
        setting_row(ui, p, "Spacing", "Space between rows.", |ui| {
            if let Some(v) = segmented_control(
                ui,
                p,
                &DensityPreset::ALL.map(|x| (x, x.label())),
                d.density,
            ) {
                d.density = v;
            }
        });
        toggle(
            ui,
            p,
            "Agents in sidebar",
            "List agents under each workspace.",
            &mut d.sidebar_show_agents,
        );
        if d.sidebar_show_agents {
            toggle(
                ui,
                p,
                "Subagents",
                "Group delegated work under its parent.",
                &mut d.list_subagents,
            );
        }
        toggle(
            ui,
            p,
            "CPU activity",
            "Highlight busy projects and workspaces.",
            &mut d.show_cpu_use,
        );
        toggle(
            ui,
            p,
            "Overview",
            "Show details beside chat when space allows.",
            &mut d.show_overview,
        );
        toggle(ui, p, "Motion", "Animate transitions and highlights.", &mut d.animate_interface);
        if d.animate_interface {
            let row = toggle(ui, p, "Home animation", "Animate the new conversation screen.", &mut d.animate_home);
            let row = row.with_max_x(ui.max_rect().right()).expand2(Vec2::new(16.0, 12.0));
            is_about_home = d.animate_home != had_home_animation || ui.rect_contains_pointer(row);
        }
        ui.min_rect()
    });
    // The preview has that screen from when the pointer comes to its row until it goes to another.
    if is_about_home {
        *scene = Scene::Home;
    } else if ui.rect_contains_pointer(options) || !d.animate_interface {
        *scene = Scene::Conversation;
    }
}

/// A row with a switch. Returns where its text is.
fn toggle(ui: &mut Ui, p: &Palette, title: &str, hint: &str, value: &mut bool) -> Rect {
    row_rule(ui, p);
    setting_row_with(ui, p, (title, hint, p.foreground_muted), |ui| {
        toggle_switch(ui, p, value, title);
    })
}

fn messages(ui: &mut Ui, p: &Palette, d: &mut AppConfig) {
    card(ui, p, |ui| {
        setting_row(
            ui,
            p,
            "Send shortcut",
            "Use Ctrl+Enter to keep Enter for new lines.",
            |ui| {
                if let Some(v) = segmented_control(
                    ui,
                    p,
                    &SendShortcut::ALL.map(|x| (x, x.label())),
                    d.send_shortcut,
                ) {
                    d.send_shortcut = v;
                }
            },
        );
        toggle(
            ui,
            p,
            "Expand reasoning",
            "Open reasoning details automatically.",
            &mut d.auto_expand_reasoning,
        );
        row_rule(ui, p);
        setting_row(
            ui,
            p,
            "Desktop alerts",
            "Choose when an agent can notify you while you’re away.",
            |ui| {
                if let Some(v) = segmented_control(
                    ui,
                    p,
                    &AlertMode::ALL.map(|x| (x, x.label())),
                    d.alert_mode(),
                ) {
                    d.set_alert_mode(v);
                }
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_wizard_keeps_existing_installations_out() {
        let legacy: AppConfig = serde_json::from_str("{}").unwrap();
        assert!(!legacy.setup_pending);
        let first = AppConfig {
            setup_pending: true,
            ..legacy
        };
        let saved = serde_json::to_string(&first).unwrap();
        assert!(
            serde_json::from_str::<AppConfig>(&saved)
                .unwrap()
                .setup_pending
        );
    }

    #[test]
    fn setup_wizard_stages_presets_and_preserves_live_changes() {
        let (ctx, mut state) = super::super::tests::test_ctx_and_state();
        let original = state.config.clone();
        let mut wizard = Wizard::new(&original);
        wizard.preset(false);
        assert_eq!(wizard.draft.alert_mode(), AlertMode::NeedsInput);
        assert!(!wizard.draft.sidebar_show_agents);
        wizard.preset(true);
        assert_eq!(wizard.draft.alert_mode(), AlertMode::Standard);
        assert!(wizard.draft.sidebar_show_agents && wizard.draft.list_subagents);
        assert_eq!(state.config, original);
        state.config.project_location = "latest".into();
        ctx.run_ui(Default::default(), |ui| wizard.finish(ui, &mut state))
            .textures_delta
            .clear();
        assert_eq!(state.config.project_location, "latest");
        assert!(state.config.sidebar_show_agents && state.config.list_subagents);
    }

    #[test]
    fn enter_goes_to_the_next_page_unless_a_control_has_the_focus() {
        let (ctx, mut state) = super::super::tests::test_ctx_and_state();
        let mut wizard = Wizard::new(&state.config);
        let steps = wizard.steps(&state);
        let mut enter = |wizard: &mut Wizard, pressed: bool| {
            let modifiers = egui::Modifiers::NONE;
            let enter = egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers };
            let input = egui::RawInput { events: vec![enter], ..Default::default() };
            ctx.run_ui(input, |ui| _ = wizard.show(ui, &mut state)).textures_delta.clear();
        };
        enter(&mut wizard, true);
        assert_eq!(wizard.step, steps[1]);
        // Still down, which egui reports as a repeat.
        enter(&mut wizard, true);
        assert_eq!(wizard.step, steps[1]);
        enter(&mut wizard, false);
        ctx.memory_mut(|m| m.request_focus(egui::Id::unique("field")));
        enter(&mut wizard, true);
        assert_eq!(wizard.step, steps[1]);
    }

    #[test]
    fn setup_wizard_renders_each_page_offline_without_saving() {
        let (ctx, mut state) = super::super::tests::test_ctx_and_state();
        let original = state.config.clone();
        let mut wizard = Wizard::new(&original);
        for step in Step::ALL {
            wizard.step = step;
            for width in [420.0, 900.0, 1440.0] {
                let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 900.0)));
                let mut out = ctx.run_ui(egui::RawInput { screen_rect, ..Default::default() }, |ui| {
                    assert!(!wizard.show(ui, &mut state))
                });
                out.textures_delta.clear();
                assert!(!out.shapes.is_empty());
            }
        }
        assert_eq!(state.config, original);
    }

    #[test]
    fn the_preview_has_room_beside_the_column_or_goes_above_the_options() {
        assert_eq!(beside(1100.0), None);
        for avail in [1142.0, 1180.0, 1300.0, 1440.0, 2560.0] {
            let Beside { column, preview, shift } = beside(avail).unwrap();
            assert!(column <= COLUMN && preview >= 470.0, "{avail}: {column} and {preview}");
            let left = (avail - column) * 0.5 - shift;
            let right = avail - (left + column + GAP + preview);
            assert!(left >= GAP - 1.0, "the column leaves a window {avail} wide: {left}");
            assert!((left - right).abs() <= 1.0, "not in the middle of a window {avail} wide: {left} and {right}");
        }
    }

    #[test]
    fn the_theme_of_the_window_can_be_kept() {
        let cards = |kind: ThemeKind, plugin: Option<&str>| {
            let (ctx, mut state) = super::super::tests::test_ctx_and_state();
            (state.config.theme, state.config.active_plugin_theme) = (kind, plugin.map(str::to_owned));
            let mut draft = state.config.clone();
            let mut out = ctx.run_ui(Default::default(), |ui| theme(ui, &state.palette, &mut draft, &state));
            out.textures_delta.clear();
            let name = |shape: &egui::epaint::ClippedShape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            };
            out.shapes.iter().filter_map(name).collect::<Vec<_>>()
        };
        assert_eq!(cards(ThemeKind::Light, None), ["Auto", "Light", "Paseo Dark"]);
        assert_eq!(cards(ThemeKind::PureBlack, None), ["Auto", "Light", "Paseo Dark", "Pure Black"]);
        assert_eq!(cards(ThemeKind::Light, Some("mine")), ["Auto", "Light", "Paseo Dark", "Plugin theme"]);
    }

    /// The texts of the preview with `change` applied to the default settings.
    fn preview_texts(change: impl Fn(&mut AppConfig), scene: Scene) -> Vec<String> {
        let (ctx, state) = super::super::tests::test_ctx_and_state();
        let mut draft = state.config.clone();
        (draft.sidebar_show_agents, draft.list_subagents, draft.show_cpu_use) = (false, false, false);
        (draft.show_overview, draft.auto_expand_reasoning) = (false, false);
        change(&mut draft);
        let rect = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(460.0, preview::HEIGHT));
        let mut out = ctx.run_ui(Default::default(), |ui| {
            preview::show(ui, &state.palette, &state.palette, &draft, scene, rect);
        });
        out.textures_delta.clear();
        let text = |shape: &egui::epaint::ClippedShape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        };
        out.shapes.iter().filter_map(text).collect()
    }

    #[test]
    fn the_preview_shows_what_an_option_adds() {
        let has = |change: fn(&mut AppConfig), scene, text: &str| preview_texts(change, scene).iter().any(|shown| shown == text);
        type Option = (fn(&mut AppConfig), Scene, &'static str);
        let options: [Option; 6] = [
            (|d| d.sidebar_show_agents = true, Scene::Conversation, "Write the switch"),
            (|d| (d.sidebar_show_agents, d.list_subagents) = (true, true), Scene::Conversation, "Check contrast"),
            (|d| d.show_cpu_use = true, Scene::Conversation, "120%"),
            (|d| d.show_overview = true, Scene::Conversation, "Overview"),
            (|d| d.auto_expand_reasoning = true, Scene::Messages, "All colors are in one file, so one switch can change them."),
            (|d| d.density = DensityPreset::Comfortable, Scene::Conversation, "dark-mode"),
        ];
        for (change, scene, text) in options {
            assert!(!has(|_| {}, scene, text), "{text} shows without its option");
            assert!(has(change, scene, text), "{text} does not show");
        }
        assert!(!has(|d| d.list_subagents = true, Scene::Conversation, "Check contrast"), "subagents need agents");
        assert!(has(|d| d.set_alert_mode(AlertMode::NeedsInput), Scene::Messages, "Rate limiting has a question"));
        assert!(!has(|d| d.set_alert_mode(AlertMode::Quiet), Scene::Messages, "Redesign is done"));
    }
}
