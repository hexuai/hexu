use super::settings::{row_rule, section_heading, setting_row, theme_card};
use super::widgets::{ButtonKind, TextButton, card, muted, page, segmented_control, toggle_switch};
use super::{dispatch_settings, voice_settings};
use crate::config::{AlertMode, AppConfig, DensityPreset, SendShortcut};
use crate::state::{ActiveView, AppState, ConnectionState};
use crate::theme::{Palette, ThemeKind};
use egui::Ui;

pub(crate) struct Wizard {
    step: usize,
    draft: AppConfig,
    voice: bool,
    import: bool,
    editing: bool,
}

const STEPS: [(&str, &str, &str); 6] = [
    (
        "setup-start",
        "Welcome to TurboPaseo",
        "How do you work? Pick a starting point or continue with your current settings.",
    ),
    (
        "setup-layout",
        "Make room for your work",
        "Choose a theme and decide what stays visible beside your conversation.",
    ),
    (
        "setup-chat",
        "Messages and interruptions",
        "Choose how to send a prompt and when agents can interrupt you.",
    ),
    (
        "setup-voice",
        "Speak your prompts",
        "Dictation turns speech into editable text. You can keep typing and set this up later in Settings → Voice.",
    ),
    (
        "setup-sessions",
        "Bring in past conversations?",
        "Continue sessions you started in a terminal or another app. You decide which sessions to import from the list.",
    ),
    (
        "setup-review",
        "Review your workspace",
        "Finish saves your desktop preferences. You can run setup again from Settings.",
    ),
];

impl Wizard {
    pub(crate) fn new(config: &AppConfig) -> Self {
        Self {
            step: 0,
            draft: config.clone(),
            voice: false,
            import: false,
            editing: false,
        }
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
        let palette = state.palette;
        let p = &palette;
        let mut close = false;
        let current = self.step;
        let (id, title, hint) = STEPS[current];
        ui.painter().rect_filled(ui.max_rect(), 0, p.surface0);
        page(ui, id, 680.0, |ui| {
            ui.add_space(12.0);
            ui.label(muted(
                p,
                format!(
                    "TurboPaseo   /   Setup     {} of {}",
                    self.step + 1,
                    STEPS.len()
                ),
            ));
            ui.add_space(8.0);
            let (bar, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 4.0), egui::Sense::hover());
            for i in 0..STEPS.len() {
                let left = |i: usize| (i as f32 * (bar.width() + 5.0) / STEPS.len() as f32).round();
                let r = egui::Rect::from_min_size(
                    bar.min + egui::vec2(left(i), 0.0),
                    egui::vec2(left(i + 1) - left(i) - 5.0, 4.0),
                );
                ui.painter()
                    .rect_filled(r, 2, if i <= self.step { p.accent } else { p.surface3 });
            }
            ui.add_space(24.0);
            if current == 0
                && !crate::motion::is_calm()
                && ui.ctx().content_rect().height() >= 700.0
            {
                let (hero, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 176.0),
                    egui::Sense::hover(),
                );
                if ui.is_rect_visible(hero) {
                    super::home::show_hero(
                        ui,
                        p,
                        hero,
                        hero.center(),
                        crate::motion::is_on()
                            && self.draft.animate_home
                            && self.draft.animate_interface,
                    );
                }
                ui.add_space(16.0);
            }
            section_heading(ui, p, title, hint);
            ui.push_id(id, |ui| match self.step {
                0 => {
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
                                    self.step += 1;
                                }
                            });
                        }
                    });
                    ui.add_space(16.0);
                    ui.label(muted(p, "You can adjust each choice before saving. Setup won’t change agent permissions."));
                }
                1 => layout(ui, p, &mut self.draft),
                2 => messages(ui, p, &mut self.draft),
                3 => self.speech(ui, p, state),
                4 => self.sessions(ui, p, state),
                _ => self.review(ui, p, state),
            });
            ui.add_space(22.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if current > 0
                    && !self.editing
                    && TextButton::new(ButtonKind::Secondary, "Back")
                        .show(ui, p)
                        .clicked()
                {
                    self.step -= 1;
                }
                let last = current == STEPS.len() - 1;
                let next = if last {
                    "Finish"
                } else if current == 0 {
                    "Customize"
                } else if current == STEPS.len() - 2 || self.editing {
                    "Review"
                } else {
                    "Continue"
                };
                if TextButton::new(ButtonKind::Primary, next)
                    .show(ui, p)
                    .clicked()
                {
                    if last {
                        self.finish(ui, state);
                        close = true;
                    } else if self.editing {
                        self.step = STEPS.len() - 1;
                        self.editing = false;
                    } else {
                        self.step += 1;
                    }
                }
                if TextButton::new(
                    ButtonKind::Ghost,
                    if current == 0 {
                        "Skip setup"
                    } else {
                        "Discard desktop changes"
                    },
                )
                .show(ui, p)
                .clicked()
                {
                    close = true;
                }
            });
        });
        if close {
            state.config.setup_pending = false;
            state.config.save();
            state.changes.everything();
        }
        if close || STEPS[self.step].0 != id {
            ui.ctx().request_repaint();
        }
        close
    }

    fn speech(&mut self, ui: &mut Ui, p: &Palette, state: &mut AppState) {
        let ConnectionState::Connected(info) = &state.connection else {
            ui.label(muted(
                p,
                "No daemon connected. Finish setup to open connection settings, then choose Voice.",
            ));
            return;
        };
        if !state.features().speech_settings {
            ui.label(muted(
                p,
                "This daemon needs an update to support speech settings.",
            ));
            return;
        }
        card(ui, p, |ui| {
            setting_row(
                ui,
                p,
                "Show dictation settings",
                &format!(
                    "Voice settings save immediately on {}, even if you discard desktop changes. Local models run there. Cloud providers receive audio and may charge for use.",
                    info.hostname
                ),
                |ui| {
                    toggle_switch(ui, p, &mut self.voice, "Show dictation settings");
                },
            )
        });
        if !self.voice {
            return;
        }
        ui.add_space(16.0);
        ui.label(muted(p,"Enable dictation and choose a provider. For local speech, apply a recommended setup for your language and hardware, then download its model. After setup, try the microphone in the message box."));
        ui.add_space(16.0);
        let out = voice_settings::show_controls(
            ui,
            p,
            voice_settings::VoiceView {
                connected: true,
                supported: true,
                config: state.daemon_config.as_mut(),
                models: &mut state.voice_models,
                drafts: &mut state.voice_drafts,
            },
            true,
        );
        dispatch_settings(state, out.daemon_patch, out.action);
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
                "Choose sessions to bring into your workspace, or start fresh and import later.",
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

    fn review(&mut self, ui: &mut Ui, p: &Palette, state: &AppState) {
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
                let model = state.voice_models.models.iter().find(|m| {
                    m.kind == "stt"
                        && site
                            .stt
                            .model
                            .as_deref()
                            .filter(|id| !id.is_empty())
                            .map_or(m.is_default, |id| id == m.id)
                });
                model.map_or_else(
                    || "Local · Check model in Settings → Voice".into(),
                    |m| format!("{} · {}", m.label, m.status.replace('_', " ")),
                )
            } else {
                site.stt.provider.clone()
            }
        } else {
            "Waiting for daemon settings".into()
        };
        card(ui, p, |ui| {
            for (step, name, value) in [
                (
                    1,
                    "Appearance",
                    format!(
                        "{} · {} · Motion {}",
                        d.active_plugin_theme.as_deref().unwrap_or(d.theme.name()),
                        d.density.label(),
                        on_off(d.animate_interface)
                    ),
                ),
                (
                    1,
                    "Workspace",
                    if visible.is_empty() {
                        "Conversation only".into()
                    } else {
                        visible.join(" · ")
                    },
                ),
                (
                    2,
                    "Messages",
                    format!(
                        "{} to send · Auto-expand reasoning {} · Alerts {}",
                        d.send_shortcut.label(),
                        on_off(d.auto_expand_reasoning),
                        d.alert_mode().label()
                    ),
                ),
                (3, "Dictation", speech),
                (
                    4,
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
                if step != 1 || name == "Workspace" {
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

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

fn layout(ui: &mut Ui, p: &Palette, d: &mut AppConfig) {
    let width = ((ui.available_width() - 16.0) / 3.0).floor();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let light = Palette::for_theme(ThemeKind::Light);
        let dark = Palette::for_theme(ThemeKind::PaseoDark);
        for (kind, colors) in [
            (ThemeKind::Auto, &[light, dark][..]),
            (ThemeKind::Light, &[light][..]),
            (ThemeKind::PaseoDark, &[dark][..]),
        ] {
            if theme_card(
                ui,
                kind.name(),
                colors,
                d.active_plugin_theme.is_none() && d.theme == kind,
                width,
                p,
            )
            .clicked()
            {
                d.theme = kind;
                d.active_plugin_theme = None;
            }
        }
    });
    ui.add_space(14.0);
    card(ui, p, |ui| {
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
        toggle(
            ui,
            p,
            "Motion",
            "Animate transitions and highlights.",
            &mut d.animate_interface,
        );
        if d.animate_interface {
            toggle(
                ui,
                p,
                "Home animation",
                "Animate the new conversation screen.",
                &mut d.animate_home,
            );
        }
    });
}

fn toggle(ui: &mut Ui, p: &Palette, title: &str, hint: &str, value: &mut bool) {
    row_rule(ui, p);
    setting_row(ui, p, title, hint, |ui| {
        toggle_switch(ui, p, value, title);
    });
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
    fn setup_wizard_renders_each_page_offline_without_saving() {
        let (ctx, mut state) = super::super::tests::test_ctx_and_state();
        let original = state.config.clone();
        let mut wizard = Wizard::new(&original);
        for step in 0..STEPS.len() {
            wizard.step = step;
            let mut out = ctx.run_ui(Default::default(), |ui| {
                assert!(!wizard.show(ui, &mut state))
            });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        }
        assert_eq!(state.config, original);
    }
}
