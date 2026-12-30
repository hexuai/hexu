mod daemon;
mod preview;
mod speech;

use self::preview::{Feature, Scene};
use super::settings::{row_rule, section_heading, setting_row, setting_row_with, theme_card};
use super::widgets::{
    ButtonKind, TextButton, Tone, badge, card, muted, neutral_fill, page_column, page_shifted,
    paint_focus_ring, paint_icon, paint_truncated_text, segmented_control, toggle_switch,
    wrapped_galley,
};
use crate::config::{AlertMode, AppConfig, DensityPreset, SendShortcut};
use crate::flow;
use crate::icons::Icon;
use crate::motion;
use crate::state::{ActiveView, AppState, ConnectionState};
use crate::theme::{Palette, ThemeKind, ui_font, ui_row};
use egui::{CornerRadius, Key, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use fastframe_fonts::Weight;

/// Optional destination a user can open right after finishing the wizard or feature tour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum QuickLaunch {
    AgentGraph,
    Spydr,
    Arena,
    Browser,
    Sortie,
    Cua,
    VibeMode,
    Resources,
    Statistics,
}

impl QuickLaunch {
    const fn label(self) -> &'static str {
        match self {
            Self::AgentGraph => "Agent graph",
            Self::Spydr => "Spydr",
            Self::Arena => "Agent arena",
            Self::Browser => "Browser",
            Self::Sortie => "Sortie VMs",
            Self::Cua => "Computer Use",
            Self::VibeMode => "Vibe mode",
            Self::Resources => "Resources",
            Self::Statistics => "Statistics",
        }
    }

    const fn icon(self) -> Icon {
        match self {
            Self::AgentGraph => Icon::Waypoints,
            Self::Spydr => Icon::GitFork,
            Self::Arena => Icon::Swords,
            Self::Browser => Icon::Globe,
            Self::Sortie => Icon::Server,
            Self::Cua => Icon::Monitor,
            Self::VibeMode => Icon::Disc3,
            Self::Resources => Icon::Cpu,
            Self::Statistics => Icon::ChartColumn,
        }
    }

    const fn feature(self) -> Feature {
        match self {
            Self::Browser => Feature::SplitPanes,
            Self::AgentGraph | Self::Spydr | Self::Arena => Feature::Orchestration,
            Self::Sortie | Self::Cua => Feature::ComputerUse,
            Self::VibeMode => Feature::VoiceVibe,
            Self::Resources | Self::Statistics => Feature::Observability,
        }
    }

    fn is_available(self, state: &AppState) -> bool {
        match self {
            Self::AgentGraph => state.config.builtin_plugin_uis.use_agent_graph(),
            Self::Spydr => state.config.builtin_plugin_uis.use_spydr(),
            Self::Arena => state.config.builtin_plugin_uis.use_agent_arena(),
            Self::Browser => true,
            Self::Sortie => state.sortie_available(),
            Self::Cua => state.cua_available(),
            Self::VibeMode => true,
            Self::Resources => state.config.builtin_plugin_uis.use_resources(),
            Self::Statistics => state.config.builtin_plugin_uis.use_statistics(),
        }
    }

    fn open(self, ctx: &egui::Context, state: &mut AppState) {
        match self {
            Self::AgentGraph => state.open_view(ActiveView::AgentGraph),
            Self::Spydr => state.open_view(ActiveView::Spydr),
            Self::Arena => state.open_view(ActiveView::Arena),
            Self::Browser => state.open_browser_view(),
            Self::Sortie => {
                state.open_view(ActiveView::Conversation);
                state.open_sortie_explorer();
            }
            Self::Cua => {
                state.open_view(ActiveView::Conversation);
                state.open_cua_explorer();
            }
            Self::VibeMode => {
                if !state.vibe.active {
                    state.toggle_vibe_mode(ctx);
                }
            }
            Self::Resources => state.open_view(ActiveView::Processes),
            Self::Statistics => state.open_view(ActiveView::Statistics),
        }
    }
}

/// Standout themes showcased directly in the interactive theme switcher.
const SHOWCASE_THEMES: [(ThemeKind, &str); 5] = [
    (ThemeKind::VistaAero, "Vista Aero"),
    (ThemeKind::LiquidGlass, "Liquid Glass"),
    (ThemeKind::Windows2000, "Win2k"),
    (ThemeKind::Light, "Light"),
    (ThemeKind::PaseoDark, "Paseo Dark"),
];

const fn feature_launches(feature: Feature) -> &'static [QuickLaunch] {
    match feature {
        Feature::Themes => &[],
        Feature::SplitPanes => &[QuickLaunch::Browser],
        Feature::Orchestration => &[QuickLaunch::AgentGraph, QuickLaunch::Spydr, QuickLaunch::Arena],
        Feature::ComputerUse => &[QuickLaunch::Cua, QuickLaunch::Sortie],
        Feature::VoiceVibe => &[QuickLaunch::VibeMode],
        Feature::Observability => &[QuickLaunch::Resources, QuickLaunch::Statistics],
    }
}

pub(crate) struct Wizard {
    step: Step,
    draft: AppConfig,
    /// Whether the dictation step shows all settings.
    advanced: bool,
    import: bool,
    editing: bool,
    /// True when opened directly as the standalone feature tour.
    tour_only: bool,
    daemon: daemon::Daemon,
    /// What the preview shows of the layout: the part that the pointer was last on the options of.
    scene: Scene,
    /// Currently highlighted capability on the Explore showcase step.
    feature: Feature,
    /// Optional view queued to open after completing onboarding.
    launch_after: Option<QuickLaunch>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Start,
    /// Interactive showcase of TurboPaseo's standout features.
    Explore,
    /// Only for those who come from Paseo.
    Daemon,
    Layout,
    Messages,
    Dictation,
    Sessions,
    Review,
}

impl Step {
    const ALL: [Self; 8] = [
        Self::Start,
        Self::Explore,
        Self::Daemon,
        Self::Layout,
        Self::Messages,
        Self::Dictation,
        Self::Sessions,
        Self::Review,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::Start => "setup-start",
            Self::Explore => "setup-explore",
            Self::Daemon => "setup-daemon",
            Self::Layout => "setup-layout",
            Self::Messages => "setup-chat",
            Self::Dictation => "setup-voice",
            Self::Sessions => "setup-sessions",
            Self::Review => "setup-review",
        }
    }

    /// The title and what the step is about.
    fn text(self, daemon: &daemon::Daemon, tour_only: bool) -> (&'static str, String) {
        let (title, hint) = match self {
            Self::Start => (
                "Welcome to TurboPaseo",
                "How do you work? Pick a starting point or continue with your current settings.",
            ),
            Self::Explore if tour_only => (
                "Explore TurboPaseo",
                "Preview standout capabilities, test signature themes live, or jump straight into any tool.",
            ),
            Self::Explore => (
                "Explore TurboPaseo",
                "See what you can do, try signature themes live, or continue straight to your workspace settings.",
            ),
            Self::Daemon => {
                let folder = daemon::data_folder();
                let hint = format!(
                    "Your projects and conversations are in {folder}. Either daemon works with them, and you can change back."
                );
                return (daemon.question(), hint);
            }
            Self::Layout => (
                "Make room for your work",
                "Choose a theme and decide what stays visible beside your conversation.",
            ),
            Self::Messages => (
                "Messages and interruptions",
                "Choose how to send a prompt and when agents can interrupt you.",
            ),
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
                "Finish saves your desktop preferences. You can run setup or the feature tour again from Settings or Help.",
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

/// Opens the interactive feature tour directly at the Explore step.
pub(super) fn open_tour(state: &mut AppState) {
    state.setup = Some(Box::new(Wizard::new_tour(&state.config)));
}

impl Wizard {
    pub(crate) fn new(config: &AppConfig) -> Self {
        Self {
            step: Step::Start,
            draft: config.clone(),
            advanced: false,
            import: false,
            editing: false,
            tour_only: false,
            daemon: daemon::Daemon::default(),
            scene: Scene::Conversation,
            feature: Feature::Themes,
            launch_after: None,
        }
    }

    pub(crate) fn new_tour(config: &AppConfig) -> Self {
        Self {
            step: Step::Explore,
            tour_only: true,
            ..Self::new(config)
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
        } else if let Some(launch) = self.launch_after.filter(|l| l.is_available(state)) {
            launch.open(ui.ctx(), state);
        } else if !matches!(state.connection, ConnectionState::Connected(_)) {
            super::settings::open_connection_section();
            state.open_view(ActiveView::Settings);
        }
    }

    /// Applies any theme chosen during the standalone feature tour and optionally opens a tool.
    fn finish_tour(&self, ui: &Ui, state: &mut AppState, immediate: Option<QuickLaunch>) {
        let d = &self.draft;
        if state.config.theme != d.theme || state.config.active_plugin_theme != d.active_plugin_theme {
            state.set_theme(ui.ctx(), d.theme);
        }
        if let Some(launch) = immediate.or(self.launch_after).filter(|l| l.is_available(state)) {
            launch.open(ui.ctx(), state);
        }
    }

    fn handle_explore_keys(&mut self, ui: &Ui) -> bool {
        if ui.ctx().egui_wants_keyboard_input() {
            return false;
        }
        let mut close = false;
        ui.input(|i| {
            if i.modifiers.any() {
                return;
            }
            if i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::ArrowDown) {
                self.feature = self.feature.step(1);
            } else if i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::ArrowUp) {
                self.feature = self.feature.step(-1);
            } else if self.tour_only && i.key_pressed(Key::Escape) {
                close = true;
            } else {
                for (idx, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6]
                    .into_iter()
                    .enumerate()
                {
                    if i.key_pressed(key) {
                        self.feature = Feature::ALL[idx];
                        break;
                    }
                }
            }
        });
        close
    }

    pub(super) fn show(&mut self, ui: &mut Ui, state: &mut AppState) -> bool {
        self.daemon.poll(ui.ctx(), state);
        let palette = state.palette;
        let p = &palette;
        let mut close = false;
        let prev_feature = self.feature;
        if self.step == Step::Explore {
            close |= self.handle_explore_keys(ui);
        }
        let step = self.step;
        let steps = self.steps(state);
        let index = steps.iter().position(|at| *at == step).unwrap_or(0);
        let (title, hint) = step.text(&self.daemon, self.tour_only);
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0, p.surface0);
        let scene = match step {
            Step::Explore => Some(Scene::Feature(self.feature)),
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
            if self.tour_only {
                ui.label(muted(
                    p,
                    format!(
                        "TurboPaseo   /   Feature tour     {} of {}",
                        self.feature.index() + 1,
                        Feature::ALL.len()
                    ),
                ));
                ui.add_space(8.0);
                paint_progress(ui, p, self.feature.index(), Feature::ALL.len());
            } else {
                ui.label(muted(p, format!("TurboPaseo   /   Setup     {} of {}", index + 1, steps.len())));
                ui.add_space(8.0);
                paint_progress(ui, p, index, steps.len());
            }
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
                Step::Explore => close |= self.explore(ui, p, state),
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
            close |= self.buttons(ui, p, state, &steps, index);
        });
        if let (Some(scene), Some(place)) = (scene, place) {
            let left = area.left() + ((area.width() - page_column(area.width(), column)) * 0.5).floor() - shift + column + GAP;
            // It stays in view while the options scroll.
            let at = Pos2::new(left, top.max(area.top() + GAP));
            let rect = Rect::from_min_size(at, Vec2::new(place.preview, ui_row(preview::HEIGHT)));
            preview::show(ui, p, &self.palette(ui.ctx(), state), &self.draft, scene, rect);
        }
        if close {
            if !self.tour_only {
                state.config.setup_pending = false;
                state.config.save();
            }
            state.changes.everything();
        }
        if close || self.step != step || self.feature != prev_feature {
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

    /// Interactive showcase grid + detail panel. Returns whether a quick-try action closed tour mode.
    fn explore(&mut self, ui: &mut Ui, p: &Palette, state: &mut AppState) -> bool {
        let mut close = false;
        let avail = ui.available_width();
        let cols: usize = if avail >= 440.0 { 2 } else { 1 };
        let gap = 8.0;
        let card_w = ((avail - gap * (cols - 1) as f32) / cols as f32).floor();

        for row in Feature::ALL.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &feature in row {
                    let selected = self.feature == feature;
                    let queued = self.launch_after.is_some_and(|l| l.feature() == feature);
                    if feature_card(ui, p, feature, selected, queued, card_w).clicked() {
                        self.feature = feature;
                    }
                }
            });
            ui.add_space(gap);
        }

        ui.add_space(6.0);
        let active = self.feature;
        card(ui, p, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(ui_row(20.0)), Sense::hover());
                paint_icon(ui, active.icon(), icon_rect.center(), 15.0, p.accent_text());
                ui.label(
                    RichText::new(active.title())
                        .font(ui_font(Weight::SemiBold, 14.0))
                        .color(p.foreground),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(muted(p, format!("{} / {}", active.index() + 1, Feature::ALL.len())));
                    if let Some(launch) = self.launch_after.filter(|l| l.feature() == active) {
                        badge(ui, p, Tone::Accent, &format!("Opens {}", launch.label()));
                    }
                });
            });
            ui.add_space(6.0);
            let desc = wrapped_galley(
                ui,
                active.description(),
                ui_font(Weight::Regular, 13.0),
                p.foreground_muted,
                ui.available_width(),
            );
            ui.label(desc);
            ui.add_space(8.0);
            for line in active.highlights() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (dot_r, _) = ui.allocate_exact_size(Vec2::new(8.0, ui_row(18.0)), Sense::hover());
                    ui.painter().circle_filled(dot_r.center(), 2.5, p.accent_bright);
                    let galley = wrapped_galley(
                        ui,
                        line,
                        ui_font(Weight::Regular, 12.5),
                        p.foreground,
                        (ui.available_width() - 4.0).max(60.0),
                    );
                    ui.label(galley);
                });
                ui.add_space(2.0);
            }

            if active == Feature::Themes {
                row_rule(ui, p);
                ui.label(
                    RichText::new("Try a signature theme live")
                        .font(ui_font(Weight::Medium, 12.5))
                        .color(p.foreground),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    for (kind, label) in SHOWCASE_THEMES {
                        let selected = self.draft.active_plugin_theme.is_none() && self.draft.theme == kind;
                        if theme_pill(ui, p, kind, label, selected).clicked() {
                            self.draft.theme = kind;
                            self.draft.active_plugin_theme = None;
                        }
                    }
                });
                ui.add_space(6.0);
                let note = if self.tour_only {
                    "Click any theme to inspect it in the preview. Done saves your pick."
                } else {
                    "Click any theme to inspect it in the preview. Your pick carries into Layout and saves on Finish."
                };
                ui.label(muted(p, note));
            } else {
                let launches: Vec<QuickLaunch> = feature_launches(active)
                    .iter()
                    .copied()
                    .filter(|l| l.is_available(state))
                    .collect();
                let has_voice_jump = !self.tour_only && active == Feature::VoiceVibe;
                if !launches.is_empty() || has_voice_jump {
                    row_rule(ui, p);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                        for launch in launches {
                            let is_queued = self.launch_after == Some(launch);
                            let label = if self.tour_only {
                                format!("Open {}", launch.label())
                            } else if is_queued {
                                format!("Queued: {}", launch.label())
                            } else {
                                format!("Open {} after setup", launch.label())
                            };
                            let kind = if is_queued { ButtonKind::Primary } else { ButtonKind::Secondary };
                            let btn = TextButton::new(kind, &label).icon(launch.icon()).show(ui, p);
                            if btn.clicked() {
                                if self.tour_only {
                                    self.finish_tour(ui, state, Some(launch));
                                    close = true;
                                } else {
                                    self.launch_after = (!is_queued).then_some(launch);
                                }
                            }
                        }
                        if has_voice_jump
                            && TextButton::new(ButtonKind::Secondary, "Configure dictation")
                                .icon(Icon::MicVocal)
                                .show(ui, p)
                                .clicked()
                        {
                            self.step = Step::Dictation;
                        }
                    });
                }
            }
        });
        ui.add_space(10.0);
        ui.label(muted(
            p,
            "Tip: Use arrow keys or 1-6 to switch cards. Reopen anytime from Help, Settings, or Ctrl+K.",
        ));
        close
    }

    /// The buttons below a step. Returns whether the wizard closes.
    fn buttons(&mut self, ui: &mut Ui, p: &Palette, state: &mut AppState, steps: &[Step], index: usize) -> bool {
        let mut close = false;
        if self.tour_only {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if TextButton::new(ButtonKind::Primary, "Done").show(ui, p).clicked() {
                    self.finish_tour(ui, state, None);
                    close = true;
                }
                if TextButton::new(ButtonKind::Secondary, "Full setup wizard").show(ui, p).clicked() {
                    self.tour_only = false;
                    self.step = Step::Start;
                }
                let theme_dirty = self.draft.theme != state.config.theme
                    || self.draft.active_plugin_theme != state.config.active_plugin_theme;
                let dismiss = if theme_dirty { "Discard theme" } else { "Close" };
                if TextButton::new(ButtonKind::Ghost, dismiss).show(ui, p).clicked() {
                    close = true;
                }
            });
            return close;
        }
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
            if let Some(launch) = self.launch_after.filter(|l| !self.import && l.is_available(state)) {
                if !std::mem::take(&mut is_first) {
                    row_rule(ui, p);
                }
                setting_row(ui, p, "Open after setup", launch.label(), |ui| {
                    if TextButton::new(ButtonKind::Secondary, "Edit")
                        .show(ui, p)
                        .clicked()
                    {
                        self.feature = launch.feature();
                        self.step = Step::Explore;
                        self.editing = true;
                    }
                });
            }
        });
        ui.add_space(16.0);
        let footer = if self.import {
            "Finish opens the session picker. You decide which sessions to import.".to_owned()
        } else if let Some(launch) = self.launch_after.filter(|l| l.is_available(state)) {
            format!("Finish saves your preferences and opens {}.", launch.label())
        } else if matches!(state.connection, ConnectionState::Connected(_)) {
            "Next, open a workspace and start a conversation.".to_owned()
        } else {
            "Offline · Finish to open Settings → Connection.".to_owned()
        };
        ui.label(muted(p, footer));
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

fn feature_card(
    ui: &mut Ui,
    p: &Palette,
    feature: Feature,
    selected: bool,
    queued: bool,
    width: f32,
) -> egui::Response {
    let height = ui_row(66.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    crate::render_cache::record_widget(&resp);
    let hot = resp.hovered() || resp.has_focus();
    let glow = motion::hover(resp.id, hot);
    let radius = CornerRadius::same(8);
    let fill = if selected {
        p.surface2
    } else {
        p.surface1.lerp_to_gamma(p.surface2, glow * 0.7)
    };
    ui.painter().rect_filled(rect, radius, fill);
    let stroke = if selected {
        Stroke::new(2.0, p.accent_bright)
    } else if hot {
        Stroke::new(1.0, p.border_focus)
    } else {
        Stroke::new(1.0, p.border)
    };
    ui.painter().rect_stroke(rect, radius, stroke, StrokeKind::Inside);
    paint_focus_ring(ui, p, rect, &resp);

    let icon_box = Rect::from_center_size(
        Pos2::new(rect.left() + 24.0, rect.center().y),
        Vec2::splat(ui_row(28.0)),
    );
    let icon_fill = if selected { p.accent.gamma_multiply(0.18) } else { neutral_fill(p) };
    ui.painter().rect_filled(icon_box, 6, icon_fill);
    paint_icon(
        ui,
        feature.icon(),
        icon_box.center(),
        14.0,
        if selected { p.accent_text() } else { p.foreground_muted },
    );

    let text_left = icon_box.right() + 10.0;
    let right_pad = if queued { 60.0 } else { 12.0 };
    let text_w = (rect.right() - right_pad - text_left).max(20.0);
    paint_truncated_text(
        ui.painter(),
        text_left,
        rect.center().y - ui_row(9.0),
        text_w,
        feature.title(),
        ui_font(Weight::SemiBold, 13.0),
        if selected { p.foreground } else { p.foreground_muted },
    );
    paint_truncated_text(
        ui.painter(),
        text_left,
        rect.center().y + ui_row(10.0),
        (rect.right() - 12.0 - text_left).max(20.0),
        feature.subtitle(),
        ui_font(Weight::Regular, 11.5),
        p.foreground_extra_muted,
    );
    if queued {
        let tag_r = Rect::from_min_size(
            Pos2::new(rect.right() - 54.0, rect.top() + 8.0),
            Vec2::new(46.0, ui_row(17.0)),
        );
        ui.painter().rect_filled(tag_r, 8, p.accent.gamma_multiply(0.18));
        paint_truncated_text(
            ui.painter(),
            tag_r.left() + 6.0,
            tag_r.center().y,
            tag_r.width() - 10.0,
            "Queued",
            ui_font(Weight::Medium, 10.0),
            p.accent_text(),
        );
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Tab,
            ui.is_enabled(),
            selected,
            format!("{}: {}", feature.title(), feature.subtitle()),
        )
    });
    resp
}

fn theme_pill(
    ui: &mut Ui,
    p: &Palette,
    kind: ThemeKind,
    label: &str,
    selected: bool,
) -> egui::Response {
    let sample = Palette::for_theme(kind);
    let galley = ui.painter().layout_no_wrap(label.to_owned(), ui_font(Weight::Medium, 12.5), p.foreground);
    let check_w = if selected { 16.0 } else { 0.0 };
    let size = Vec2::new((28.0 + galley.size().x + check_w + 12.0).ceil(), ui_row(30.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    crate::render_cache::record_widget(&resp);
    let hot = resp.hovered() || resp.has_focus();
    let glow = motion::hover(resp.id, hot);
    let radius = CornerRadius::same(7);
    let fill = if selected {
        p.surface2
    } else {
        p.surface0.lerp_to_gamma(p.surface2, glow * 0.8)
    };
    ui.painter().rect_filled(rect, radius, fill);
    let stroke = if selected {
        Stroke::new(1.5, p.accent_bright)
    } else if hot {
        Stroke::new(1.0, p.border_focus)
    } else {
        Stroke::new(1.0, p.border)
    };
    ui.painter().rect_stroke(rect, radius, stroke, StrokeKind::Inside);
    paint_focus_ring(ui, p, rect, &resp);

    // Dual-tone theme swatch distinguishing dark aurora Vista Aero from luminous Liquid Glass and Win2k.
    let swatch = Rect::from_center_size(Pos2::new(rect.left() + 14.0, rect.center().y), Vec2::splat(13.0));
    let primary = if let Some(g) = sample.glass {
        g.aurora_base
    } else if sample.win2k {
        crate::win2k::DESKTOP
    } else {
        sample.surface0
    };
    let secondary = if let Some(g) = sample.glass {
        g.aurora_cyan
    } else {
        kind.swatch()
    };
    ui.painter().rect_filled(swatch, 3, primary);
    let right_half = Rect::from_min_max(Pos2::new(swatch.center().x, swatch.top()), swatch.max);
    ui.painter().rect_filled(right_half, CornerRadius { ne: 3, se: 3, nw: 0, sw: 0 }, secondary);
    ui.painter().rect_stroke(swatch, 3, Stroke::new(1.0, p.border_accent), StrokeKind::Inside);

    paint_truncated_text(
        ui.painter(),
        swatch.right() + 7.0,
        rect.center().y,
        galley.size().x + 2.0,
        label,
        ui_font(Weight::Medium, 12.5),
        if selected { p.foreground } else { p.foreground_muted },
    );
    if selected {
        paint_icon(ui, Icon::Check, Pos2::new(rect.right() - 12.0, rect.center().y), 12.0, p.accent_text());
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), selected, kind.name())
    });
    resp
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
    let mut themes: Vec<(ThemeKind, Option<String>, Vec<Palette>)> = vec![
        (ThemeKind::Auto, None, pair.to_vec()),
        (ThemeKind::Light, None, vec![light]),
        (ThemeKind::PaseoDark, None, vec![dark]),
    ];
    // Another theme is only there if the window has it already or was picked in Explore.
    let own = (state.config.theme, state.config.active_plugin_theme.clone());
    if own.1.is_some() || themes.iter().all(|(kind, ..)| *kind != own.0) {
        themes.push((own.0, own.1, vec![state.palette]));
    }
    if d.active_plugin_theme.is_none() && themes.iter().all(|(kind, ..)| *kind != d.theme) {
        let chosen = Palette::for_theme_resolved(d.theme, ui.ctx().system_theme() != Some(egui::Theme::Light));
        themes.push((d.theme, None, vec![chosen]));
    }
    let count = themes.len() as f32;
    let width = ((ui.available_width() - 8.0 * (count - 1.0)) / count).floor();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (kind, plugin, colors) in themes {
            let name = if plugin.is_some() { "Plugin theme" } else { kind.name() };
            let selected = d.active_plugin_theme == plugin && (plugin.is_some() || d.theme == kind);
            if theme_card(ui, name, &colors, selected, width, p).clicked() {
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

    #[test]
    fn feature_showcase_renders_all_cards_and_distinct_glass_previews() {
        let (ctx, mut state) = super::super::tests::test_ctx_and_state();
        let mut wizard = Wizard::new_tour(&state.config);
        for feature in Feature::ALL {
            wizard.feature = feature;
            for (width, animate) in [(420.0, false), (1440.0, true)] {
                wizard.draft.animate_interface = animate;
                let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 900.0)));
                let mut out = ctx.run_ui(egui::RawInput { screen_rect, ..Default::default() }, |ui| {
                    assert!(!wizard.show(ui, &mut state));
                });
                out.textures_delta.clear();
                assert!(!out.shapes.is_empty(), "{feature:?} produced no shapes");
            }
        }

        let preview_for = |kind: ThemeKind| -> Vec<String> {
            let mut draft = state.config.clone();
            draft.theme = kind;
            draft.active_plugin_theme = None;
            let pal = Palette::for_theme(kind);
            let rect = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(480.0, preview::HEIGHT));
            let mut out = ctx.run_ui(Default::default(), |ui| {
                preview::show(ui, &state.palette, &pal, &draft, Scene::Feature(Feature::Themes), rect);
            });
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                    _ => None,
                })
                .collect()
        };
        let vista = preview_for(ThemeKind::VistaAero);
        let liquid = preview_for(ThemeKind::LiquidGlass);
        let win2k = preview_for(ThemeKind::Windows2000);
        assert!(vista.iter().any(|t| t.contains("Windows Vista Aero")), "{vista:?}");
        assert!(liquid.iter().any(|t| t.contains("macOS Liquid Glass")), "{liquid:?}");
        assert!(win2k.iter().any(|t| t.contains("Windows 2000")), "{win2k:?}");
        assert_ne!(vista, liquid, "Vista Aero and Liquid Glass previews must stay distinct");

        for (feature, needle) in [
            (Feature::SplitPanes, "Terminal · zsh"),
            (Feature::Orchestration, "Agent Graph · Live orbital topology"),
            (Feature::ComputerUse, "sortie-vm-01 · Isolated desktop"),
            (Feature::VoiceVibe, "Vibe Mode · Local Voice"),
            (Feature::Observability, "src/render.rs · Syntax diff"),
        ] {
            let texts = preview_texts(|_| {}, Scene::Feature(feature));
            assert!(
                texts.iter().any(|t| t == needle),
                "{feature:?} preview missing {needle:?}: {texts:?}"
            );
        }
    }

    #[test]
    fn feature_showcase_keyboard_navigation_and_tour_escape() {
        let (ctx, mut state) = super::super::tests::test_ctx_and_state();
        let mut tour = Wizard::new_tour(&state.config);
        assert_eq!(tour.step, Step::Explore);
        assert_eq!(tour.feature, Feature::Themes);

        let send_key = |wizard: &mut Wizard, state: &mut AppState, key: Key| -> bool {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 900.0))),
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            };
            let mut closed = false;
            let mut out = ctx.run_ui(input, |ui| {
                closed = wizard.show(ui, state);
            });
            out.textures_delta.clear();
            closed
        };

        assert!(!send_key(&mut tour, &mut state, Key::ArrowRight));
        assert_eq!(tour.feature, Feature::SplitPanes);
        assert!(!send_key(&mut tour, &mut state, Key::Num6));
        assert_eq!(tour.feature, Feature::Observability);
        assert!(!send_key(&mut tour, &mut state, Key::ArrowRight));
        assert_eq!(tour.feature, Feature::Themes);
        assert!(!send_key(&mut tour, &mut state, Key::ArrowLeft));
        assert_eq!(tour.feature, Feature::Observability);

        // Escape dismisses standalone tour mode without altering config.
        let before = state.config.clone();
        tour.draft.theme = ThemeKind::VistaAero;
        assert!(send_key(&mut tour, &mut state, Key::Escape));
        assert_eq!(state.config, before);

        // Escape does not dismiss the full onboarding wizard while on Explore.
        let mut full = Wizard::new(&state.config);
        full.step = Step::Explore;
        assert!(!send_key(&mut full, &mut state, Key::Escape));
    }

    #[test]
    fn feature_tour_live_theme_switch_and_quick_launch() {
        let (ctx, mut state) = super::super::tests::test_ctx_and_state();
        state.config.theme = ThemeKind::PaseoDark;
        state.config.builtin_plugin_uis.enabled = true;
        state.config.builtin_plugin_uis.statistics = true;
        state.config.builtin_plugin_uis.agent_graph = true;

        open_tour(&mut state);
        let mut tour = state.setup.take().expect("tour opened");
        assert!(tour.tour_only);
        assert_eq!(tour.step, Step::Explore);

        tour.draft.theme = ThemeKind::LiquidGlass;
        tour.draft.active_plugin_theme = None;
        assert_eq!(state.config.theme, ThemeKind::PaseoDark);

        ctx.run_ui(Default::default(), |ui| {
            tour.finish_tour(ui, &mut state, Some(QuickLaunch::Statistics));
        })
        .textures_delta
        .clear();
        assert_eq!(state.config.theme, ThemeKind::LiquidGlass);
        assert_eq!(state.active_view, ActiveView::Statistics);

        // Full wizard finish opens a queued QuickLaunch when session import is off.
        let mut wizard = Wizard::new(&state.config);
        wizard.draft.theme = ThemeKind::VistaAero;
        wizard.launch_after = Some(QuickLaunch::AgentGraph);
        ctx.run_ui(Default::default(), |ui| wizard.finish(ui, &mut state))
            .textures_delta
            .clear();
        assert_eq!(state.config.theme, ThemeKind::VistaAero);
        assert_eq!(state.active_view, ActiveView::AgentGraph);
    }
}
