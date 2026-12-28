//! How the daemon runs agents. These settings apply to every window and phone connected to it.

use crate::icons::Icon;
use crate::protocol::{DaemonConfig, ProviderSnapshotEntry};
use crate::state::plural;
use crate::theme::Palette;
use crate::ui::settings::{field_label, row_rule, section_gap, section_heading, setting_row, setting_row_with};
use crate::ui::widgets::{ButtonKind, TextButton, Tone, card, growing_field, muted, notice, toggle_switch};
use egui::Ui;
use serde_json::{Value, json};

/// What the daemon tells an agent that it resumes, unless it is set.
const RESUME_PROMPT: &str = "Resume working.";

/// Prompts that are typed and not saved yet.
#[derive(Clone, Debug, Default)]
pub struct Drafts {
    resume_prompt: Option<String>,
    system_prompt: Option<String>,
}

pub struct DaemonView<'a> {
    /// `None` without a connection.
    pub config: Option<&'a mut DaemonConfig>,
    pub providers: &'a mut [ProviderSnapshotEntry],
    pub drafts: &'a mut Drafts,
}

/// The rows of a card with a rule between them. A setting that the daemon does not have gets none.
struct Rows<'a> {
    ui: &'a mut Ui,
    p: &'a Palette,
    empty: bool,
    patch: Option<Value>,
}

impl Rows<'_> {
    fn separate(&mut self) {
        if !std::mem::take(&mut self.empty) {
            row_rule(self.ui, self.p);
        }
    }

    fn switch(&mut self, on: &mut Option<bool>, title: &str, hint: &str, patch: impl FnOnce(bool) -> Value) {
        let Some(on) = on else {
            return;
        };
        self.separate();
        let changed = &mut self.patch;
        setting_row(self.ui, self.p, title, hint, |ui| {
            if toggle_switch(ui, self.p, on, title) {
                *changed = Some(patch(*on));
            }
        });
    }
}

/// A card of settings. Returns what the user changed in it.
fn rows(ui: &mut Ui, p: &Palette, content: impl FnOnce(&mut Rows<'_>)) -> Option<Value> {
    card(ui, p, |ui| {
        let mut rows = Rows { ui, p, empty: true, patch: None };
        content(&mut rows);
        rows.patch
    })
}

/// A prompt with buttons that show while it differs from the saved one. An empty one is saved as
/// `default`. Returns the prompt to save.
fn prompt_field(
    ui: &mut Ui,
    p: &Palette,
    id: &str,
    saved: &mut String,
    draft: &mut Option<String>,
    (hint, default): (&str, &str),
) -> Option<String> {
    let mut text = draft.clone().unwrap_or_else(|| saved.clone());
    let width = ui.available_width();
    if growing_field(ui, p, id, &mut text, hint, width).changed() {
        *draft = Some(text.clone()).filter(|text| text != saved);
    }
    draft.as_ref()?;
    ui.add_space(8.0);
    let (save, discard) = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let save = TextButton::new(ButtonKind::Primary, "Save").show(ui, p).clicked();
            let discard = TextButton::new(ButtonKind::Secondary, "Discard").show(ui, p).clicked();
            (save, discard)
        })
        .inner;
    if save || discard {
        *draft = None;
    }
    save.then(|| {
        let text = if text.trim().is_empty() { default.to_owned() } else { text };
        saved.clone_from(&text);
        text
    })
}

/// Shows the settings and changes `daemon` at once. Returns what to tell the daemon.
pub fn show(ui: &mut Ui, p: &Palette, daemon: DaemonView<'_>) -> Option<Value> {
    let DaemonView { config, providers, drafts } = daemon;
    let Some(config) = config else {
        notice(ui, p, Icon::Info, Tone::Warning, "Not connected. The daemon keeps these settings.");
        return None;
    };

    section_heading(ui, p, "Running agents", "Applies to everyone who is connected to this daemon.");
    let mut patch = rows(ui, p, |rows| {
        rows.switch(
            &mut config.resume_on_startup,
            "Resume after a restart",
            "Agents that worked when the daemon stopped carry on by themselves.",
            |on| json!({ "resumeOnStartup": on }),
        );
        if config.resume_on_startup == Some(true)
            && let Some(saved) = &mut config.resume_prompt
        {
            rows.ui.add_space(8.0);
            field_label(rows.ui, p, "What they are told");
            let prompts = (RESUME_PROMPT, RESUME_PROMPT);
            let draft = &mut drafts.resume_prompt;
            if let Some(text) = prompt_field(rows.ui, p, "resume_prompt", saved, draft, prompts) {
                rows.patch = Some(json!({ "resumePrompt": text }));
            }
        }
        rows.switch(
            &mut config.idle_runtime_cleanup,
            "Release idle agents",
            "Stops the process of an agent after an idle hour. A message starts it again.",
            |on| json!({ "idleRuntimeCleanup": on }),
        );
        rows.switch(
            &mut config.auto_archive_after_merge,
            "Archive merged workspaces",
            "Archives a clean workspace once its pull request is merged.",
            |on| json!({ "autoArchiveAfterMerge": on }),
        );
        if rows.empty {
            rows.ui.label(muted(p, "Requires a connected daemon that supports these settings."));
        }
    });

    if let Some(saved) = &mut config.append_system_prompt {
        section_gap(ui);
        section_heading(ui, p, "System prompt", "Added to the instructions of every agent.");
        card(ui, p, |ui| {
            let prompts = ("Always keep replies concise.", "");
            let draft = &mut drafts.system_prompt;
            if let Some(text) = prompt_field(ui, p, "system_prompt", saved, draft, prompts) {
                patch = Some(json!({ "appendSystemPrompt": text }));
            }
        });
    }

    let has_legacy_browser_tools = config.browser_tools.is_some();
    if let Some(tools) = &mut config.tools {
        section_gap(ui);
        section_heading(ui, p, "Tools", "What Paseo and its plugins let agents do.");
        let changed = rows(ui, p, |rows| {
            rows.switch(
                &mut tools.enabled,
                "Give tools to agents",
                "Off also takes away the tools of plugins.",
                |on| json!({ "tools": { "enabled": on } }),
            );
            if tools.enabled == Some(false) {
                return;
            }
            let groups = &mut tools.groups;
            for (on, key, title, hint) in [
                (
                    &mut groups.orchestration,
                    "orchestration",
                    "Orchestration",
                    "Workspaces, other agents, terminals and scripts.",
                ),
                (&mut groups.schedules, "schedules", "Schedules", "Schedules and heartbeats."),
                (
                    &mut groups.change_requests,
                    "changeRequests",
                    "Pull requests",
                    "Watching pull requests and merge requests.",
                ),
                (
                    &mut groups.browser,
                    "browser",
                    "Browser",
                    "Browser tabs in Paseo with your logins. Only for agents you trust.",
                ),
            ] {
                rows.switch(on, title, hint, |on| {
                    if key == "browser" && has_legacy_browser_tools {
                        json!({
                            "tools": { "groups": { "browser": on } },
                            "browserTools": { "enabled": on },
                        })
                    } else {
                        json!({ "tools": { "groups": { key: on } } })
                    }
                });
            }
        });
        patch = patch.or(changed);
    }

    if !providers.is_empty() {
        section_gap(ui);
        section_heading(ui, p, "Providers", "Which agents can be started.");
        let changed = rows(ui, p, |rows| {
            for entry in providers {
                rows.separate();
                let (note, tone) = provider_note(entry);
                let color = tone.map_or(p.foreground_muted, |tone| tone.color(p));
                let name = entry.label.as_deref().unwrap_or(&entry.provider);
                let mut on = entry.enabled.unwrap_or(true);
                let mut toggled = false;
                setting_row_with(rows.ui, p, (name, &note, color), |ui| {
                    toggled = toggle_switch(ui, p, &mut on, name);
                });
                if toggled {
                    entry.enabled = Some(on);
                    rows.patch = Some(json!({ "providers": { entry.provider.as_str(): { "enabled": on } } }));
                }
            }
        });
        patch = patch.or(changed);
    }
    patch
}

/// What the daemon found out about a provider.
fn provider_note(entry: &ProviderSnapshotEntry) -> (String, Option<Tone>) {
    if entry.enabled == Some(false) {
        return ("Off".to_owned(), None);
    }
    match (entry.error.as_deref(), entry.status.as_deref()) {
        (Some(error), _) => (error.lines().next().unwrap_or_default().to_owned(), Some(Tone::Danger)),
        (None, Some("loading")) => ("Looking for models".to_owned(), None),
        (None, Some("unavailable")) => ("Not installed".to_owned(), None),
        _ => {
            let models = entry.models.as_ref().map_or(0, Vec::len);
            (plural(models, "model"), None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{ToolGroups, ToolSettings};
    use crate::theme::ThemeKind;
    use egui::{Pos2, Rect, Vec2};

    struct Page {
        ctx: egui::Context,
        config: Option<DaemonConfig>,
        providers: Vec<ProviderSnapshotEntry>,
        drafts: Drafts,
        controls: Vec<(String, Pos2)>,
        patches: Vec<Value>,
        time: f64,
    }

    impl Page {
        fn new(config: Option<DaemonConfig>) -> Self {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let codex = ProviderSnapshotEntry {
                provider: "codex".into(),
                label: Some("Codex".into()),
                enabled: Some(true),
                ..Default::default()
            };
            let mut page = Self {
                ctx,
                config,
                providers: vec![codex],
                drafts: Drafts::default(),
                controls: Vec::new(),
                patches: Vec::new(),
                time: 0.0,
            };
            page.pass(Vec::new());
            page
        }

        fn pass(&mut self, events: Vec<egui::Event>) {
            self.time += 0.1;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(700.0, 1600.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut patch = None;
            let mut output = self.ctx.run_ui(input, |ui| {
                ui.set_width(660.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                let daemon = DaemonView {
                    config: self.config.as_mut(),
                    providers: &mut self.providers,
                    drafts: &mut self.drafts,
                };
                patch = show(ui, &Palette::for_theme(ThemeKind::Light), daemon);
            });
            let update = output.platform_output.accesskit_update.take().expect("accessible names");
            output.drop_without_applying_deltas();
            let named = |(_, node): &(_, egui::accesskit::Node)| {
                let at = node.bounds()?;
                let center = Pos2::new((at.x0 + at.x1) as f32, (at.y0 + at.y1) as f32) * 0.5;
                Some((node.label().or_else(|| node.value())?.to_owned(), center))
            };
            self.controls = update.nodes.iter().filter_map(named).collect();
            self.patches.extend(patch);
        }

        fn shows(&self, name: &str) -> bool {
            self.controls.iter().any(|(control, _)| control == name)
        }

        fn click(&mut self, name: &str) {
            let pos = self.controls.iter().find(|(control, _)| control == name);
            let pos = pos.unwrap_or_else(|| panic!("no {name} in {:?}", self.controls)).1;
            self.time += 1.0;
            self.pass(vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.pass(vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
            self.pass(Vec::new());
        }
    }

    fn full() -> DaemonConfig {
        let on = Some(true);
        DaemonConfig {
            tools: Some(ToolSettings {
                enabled: on,
                groups: ToolGroups { orchestration: on, schedules: on, change_requests: on, browser: Some(false) },
            }),
            auto_archive_after_merge: Some(false),
            idle_runtime_cleanup: on,
            resume_on_startup: Some(false),
            resume_prompt: Some(RESUME_PROMPT.into()),
            append_system_prompt: Some(String::new()),
            ..Default::default()
        }
    }

    #[test]
    fn a_switch_changes_only_its_own_setting() {
        let mut page = Page::new(Some(full()));
        for name in ["Resume after a restart", "Release idle agents", "Browser", "Codex"] {
            page.click(name);
        }
        let expected = [
            json!({ "resumeOnStartup": true }),
            json!({ "idleRuntimeCleanup": false }),
            json!({ "tools": { "groups": { "browser": true } } }),
            json!({ "providers": { "codex": { "enabled": false } } }),
        ];
        assert_eq!(page.patches, expected);
        assert_eq!(page.config.as_ref().unwrap().idle_runtime_cleanup, Some(false), "shows at once");
        page.click("Give tools to agents");
        assert!(!page.shows("Browser"), "groups do nothing while tools are off");
    }

    #[test]
    fn settings_the_daemon_does_not_have_are_left_out() {
        let page = Page::new(Some(DaemonConfig { auto_archive_after_merge: Some(true), ..Default::default() }));
        assert!(page.shows("Archive merged workspaces"));
        assert!(!page.shows("Resume after a restart") && !page.shows("Give tools to agents"));
        let why = "Requires a connected daemon that supports these settings.";
        assert!(!page.shows(why));
        assert!(Page::new(Some(DaemonConfig::default())).shows(why), "an empty card says why");
        let page = Page::new(None);
        assert!(!page.shows("Codex"), "without a connection nothing can be changed");
    }

    #[test]
    fn a_prompt_is_sent_when_it_is_saved() {
        let mut page = Page::new(Some(full()));
        assert!(!page.shows("Save"));
        page.drafts.system_prompt = Some("Be brief.".into());
        page.pass(Vec::new());
        page.click("Discard");
        assert!(page.patches.is_empty() && !page.shows("Save"));
        page.drafts.system_prompt = Some("Be brief.".into());
        page.pass(Vec::new());
        page.click("Save");
        assert_eq!(page.patches, [json!({ "appendSystemPrompt": "Be brief." })]);
        assert!(!page.shows("Save"));
    }

    #[test]
    fn an_empty_resume_prompt_goes_back_to_the_default() {
        let mut page = Page::new(Some(DaemonConfig {
            resume_on_startup: Some(true),
            resume_prompt: Some("Go on.".into()),
            ..Default::default()
        }));
        page.drafts.resume_prompt = Some(" ".into());
        page.pass(Vec::new());
        page.click("Save");
        assert_eq!(page.patches, [json!({ "resumePrompt": RESUME_PROMPT })]);
    }

    #[test]
    fn legacy_browser_tools_config_normalizes_and_patches_both_fields() {
        let cfg = serde_json::from_value::<DaemonConfig>(json!({
            "browserTools": { "enabled": true }
        }))
        .unwrap()
        .normalize();
        assert_eq!(cfg.tools.unwrap().groups.browser, Some(true));
        let mut page = Page::new(Some(cfg));
        assert!(page.shows("Browser"));
        page.click("Browser");
        assert_eq!(
            page.patches,
            [json!({
                "tools": { "groups": { "browser": false } },
                "browserTools": { "enabled": false }
            })]
        );
    }

    #[test]
    fn a_provider_says_why_it_cannot_be_used() {
        let entry = |enabled, status: &str, error: Option<&str>| ProviderSnapshotEntry {
            enabled: Some(enabled),
            status: Some(status.into()),
            error: error.map(Into::into),
            ..Default::default()
        };
        assert_eq!(provider_note(&entry(false, "unavailable", None)).0, "Off");
        assert_eq!(provider_note(&entry(true, "unavailable", None)).0, "Not installed");
        let failed = provider_note(&entry(true, "error", Some("No login\nat x.js")));
        assert_eq!(failed.0, "No login");
        assert!(failed.1.is_some());
    }
}
