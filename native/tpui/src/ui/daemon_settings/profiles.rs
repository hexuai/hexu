use super::*;
use crate::display::{model_name, provider_name, single_line_summary};
use crate::protocol::{AgentProfile, ProviderControlsKey};
use crate::state::CachedProviderControls;
use crate::ui::widgets::{confirm_dialog, model_menu, model_menu_width};

#[derive(Clone, Debug, Default)]
pub(crate) struct Profiles {
    query: String,
    editor: Option<Editor>,
    removing: Option<AgentProfile>,
    error: Option<String>,
    pub(crate) saving: bool,
}

#[derive(Clone, Debug)]
struct Editor {
    original: Option<AgentProfile>,
    draft: AgentProfile,
    options: String,
}

impl Editor {
    fn new(mut draft: AgentProfile, copy: bool) -> Self {
        let original = (!draft.id.is_empty()).then(|| draft.clone());
        if copy {
            draft.name.push_str(" copy");
        }
        if copy || original.is_none() {
            draft.id = crate::browser::new_uuid_v4();
        }
        draft.options = Some(draft.options.take().or(draft.feature_values.take()).unwrap_or_default());
        let options = draft
            .options()
            .filter(|map| !map.is_empty())
            .map(|map| serde_json::to_string_pretty(map).unwrap())
            .unwrap_or_default();
        Self {
            original,
            draft,
            options,
        }
    }

    fn value(&self) -> Result<AgentProfile, String> {
        let mut profile = self.draft.clone();
        profile.name = profile.name.trim().to_owned();
        if profile.name.is_empty() || profile.provider.is_empty() {
            return Err("Enter a name and choose a provider.".into());
        }
        profile.notes = profile.notes.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        // The daemon preserves an omitted prompt or option map on edits.
        profile.system_prompt = Some(profile.system_prompt.unwrap_or_default().trim().to_owned());
        profile.options = Some(if self.options.trim().is_empty() {
            Default::default()
        } else {
            serde_json::from_str(&self.options).map_err(|e| format!("Enter provider options as a JSON object. {e}"))?
        });
        profile.feature_values = None;
        Ok(profile)
    }

    fn controls_key(&self) -> ProviderControlsKey {
        ProviderControlsKey {
            provider: self.draft.provider.clone(),
            cwd: String::new(),
            model: self.draft.model.clone(),
            mode_id: self.draft.mode_id.clone(),
            thinking_option_id: self.draft.thinking_option_id.clone(),
        }
    }

    fn controls(&mut self, ui: &mut Ui, p: &Palette, controls: &CachedProviderControls) {
        let mut options = controls.default_options.clone();
        if let Some(overrides) = self.draft.options() {
            options.extend(overrides.clone());
        }
        ui.horizontal_wrapped(|ui| {
            let provider = &self.draft.provider;
            let model = self.draft.model.as_deref().unwrap_or_default();
            for control in &controls.controls {
                let Some(pill) = crate::ui::composer::option_control_pill(p, provider, model, control, &options) else {
                    continue;
                };
                let picked = crate::ui::composer::show_option_control(
                    ui,
                    p,
                    "profile_option",
                    provider,
                    model,
                    control,
                    &options,
                    &pill,
                    180.0,
                    true,
                );
                if let Some((key, _, value)) = picked {
                    let overrides = self.draft.options.get_or_insert_default();
                    if value.is_null() {
                        overrides.remove(&key);
                    } else {
                        overrides.insert(key, value);
                    }
                    self.options = serde_json::to_string_pretty(overrides).unwrap();
                }
            }
        });
    }

    fn fields(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        providers: &[ProviderSnapshotEntry],
        controls: Option<&CachedProviderControls>,
    ) {
        let key = self.controls_key();
        let draft = &mut self.draft;
        let width = ui.available_width();
        field_label(ui, p, "Name");
        text_field(
            ui,
            p,
            "name",
            &mut draft.name,
            "Profile name",
            width,
            FieldStyle::default(),
        );
        ui.add_space(8.0);
        field_label(ui, p, "Description");
        growing_field(
            ui,
            p,
            "notes",
            draft.notes.get_or_insert_default(),
            "When to use this profile. Shared with agents.",
            width,
        );
        ui.add_space(10.0);
        let style = |menu_width| SelectStyle {
            width: Some(width.min(240.0)),
            menu_width,
            ..Default::default()
        };
        setting_row(ui, p, "Provider", "", |ui| {
            let label = if draft.provider.is_empty() {
                "Choose provider".into()
            } else {
                provider_name(providers, &draft.provider)
            };
            select(ui, p, "provider", &label, style(260.0), |ui| {
                if let Some(provider) = crate::ui::new_workspace::provider_menu(ui, p, providers, &draft.provider) {
                    draft.provider = provider;
                    draft.model = None;
                    draft.thinking_option_id = None;
                    draft.mode_id = None;
                    self.options.clear();
                    draft.options = Some(Default::default());
                }
            });
        });
        let entry = providers.iter().find(|entry| entry.provider == draft.provider);
        let models = entry.and_then(|e| e.models.as_deref()).unwrap_or_default();
        setting_row(ui, p, "Model", "", |ui| {
            let name = draft
                .model
                .as_deref()
                .map(|id| model_name(providers, &draft.provider, id).into_owned());
            let style = style(model_menu_width(ui, &draft.provider, models, true));
            select(
                ui,
                p,
                "model",
                name.as_deref().unwrap_or("Provider default"),
                style,
                |ui| {
                    if let Some(model) = model_menu(ui, p, &draft.provider, models, draft.model.as_deref(), true, 0.0)
                        && model != draft.model
                    {
                        draft.model = model;
                        draft.thinking_option_id = None;
                    }
                },
            );
        });
        let modes = entry.and_then(|e| e.modes.as_deref()).unwrap_or_default();
        choice(
            ui,
            p,
            "Mode",
            &mut draft.mode_id,
            modes.iter().map(|m| (m.id.as_str(), m.label.as_str())),
        );
        let model = match &draft.model {
            Some(id) => models.iter().find(|m| m.id == *id),
            None => models
                .iter()
                .find(|m| m.is_default == Some(true))
                .or_else(|| models.first()),
        };
        let levels = model.and_then(|m| m.thinking_options.as_deref()).unwrap_or_default();
        choice(
            ui,
            p,
            "Thinking",
            &mut draft.thinking_option_id,
            levels.iter().map(|m| (m.id.as_str(), m.label.as_str())),
        );
        ui.add_space(8.0);
        field_label(ui, p, "System prompt");
        growing_field(
            ui,
            p,
            "system",
            draft.system_prompt.get_or_insert_default(),
            "Instructions for new agents only",
            width,
        );
        ui.add_space(8.0);
        ui.collapsing("Appearance and provider options", |ui| {
            let icons = [
                "code",
                "terminal",
                "bug",
                "wrench",
                "hammer",
                "flask",
                "testTube",
                "microscope",
                "search",
                "eye",
                "palette",
                "feather",
                "pencil",
                "fileText",
                "book",
                "rocket",
                "package",
                "boxes",
                "server",
                "database",
                "cpu",
                "cloud",
                "globe",
                "gitBranch",
                "layers",
                "compass",
                "brain",
                "sparkles",
                "shield",
            ];
            let colors = [
                "violet", "sky", "emerald", "orange", "pink", "indigo", "teal", "red", "amber", "blue",
            ];
            choice(ui, p, "Icon", &mut draft.icon, icons.into_iter().map(|id| (id, id)));
            choice(ui, p, "Color", &mut draft.color, colors.into_iter().map(|id| (id, id)));
            field_label(ui, p, "Provider options (JSON)");
            if growing_field(ui, p, "options", &mut self.options, "{}", ui.available_width()).changed() {
                draft.options = if self.options.trim().is_empty() {
                    Some(Default::default())
                } else {
                    serde_json::from_str(&self.options).ok()
                };
            }
        });
        if let Some(controls) = controls.filter(|c| c.error.is_none() && !c.controls.is_empty())
            && self.draft.options.is_some()
            && self.controls_key() == key
        {
            ui.add_space(8.0);
            self.controls(ui, p, controls);
        }
    }
}

fn choice<'a>(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    value: &mut Option<String>,
    choices: impl Iterator<Item = (&'a str, &'a str)> + Clone,
) {
    if choices.clone().next().is_none() && value.is_none() {
        return;
    }
    let label = value
        .as_deref()
        .map(|v| choices.clone().find(|(id, _)| *id == v).map_or(v, |(_, name)| name))
        .unwrap_or("Default")
        .to_owned();
    setting_row(ui, p, title, "", |ui| {
        let style = SelectStyle {
            width: Some(240.0),
            menu_width: 260.0,
            ..Default::default()
        };
        select(ui, p, title, &label, style, |ui| {
            for (id, name) in std::iter::once((None, "Default")).chain(choices.map(|(id, name)| (Some(id), name))) {
                let row = MenuRow {
                    label: name,
                    selected: value.as_deref() == id,
                    ..Default::default()
                };
                if menu_row(ui, p, row).clicked() {
                    *value = id.map(str::to_owned);
                }
            }
        });
    });
}

impl Profiles {
    pub(crate) fn controls_key(&self) -> Option<ProviderControlsKey> {
        self.editor.as_ref().map(Editor::controls_key)
    }

    pub(crate) fn finish(&mut self, error: Option<String>) {
        self.saving = false;
        if error.is_none() {
            self.editor = None;
        }
        self.error = error;
    }

    fn patch(
        &mut self,
        profiles: &[AgentProfile],
        original: Option<&AgentProfile>,
        value: Option<AgentProfile>,
    ) -> Option<Value> {
        let mut next = profiles.to_vec();
        if let Some(original) = original {
            let Some(i) = next.iter().position(|p| p == original) else {
                self.error = Some("This profile changed on the daemon. Reopen it before saving.".into());
                return None;
            };
            if let Some(value) = value {
                if original.id == value.id {
                    next[i] = value;
                } else {
                    next.insert(i + 1, value);
                }
            } else {
                next.remove(i);
            }
        } else if let Some(value) = value {
            next.push(value);
        }
        self.error = None;
        Some(json!({ "agentProfiles": next }))
    }

    fn row(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        profile: &AgentProfile,
        providers: &[ProviderSnapshotEntry],
        order: Option<(usize, &[AgentProfile])>,
        patch: &mut Option<Value>,
    ) {
        row_rule(ui, p);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(18.0), egui::Sense::hover());
            crate::ui::widgets::paint_icon(ui, profile.icon(), rect.center(), 16.0, profile.tint(p));
            let width = ui.available_width();
            let title = egui::RichText::new(&profile.name)
                .font(crate::ui::settings::heading_font())
                .color(p.foreground);
            ui.allocate_ui_with_layout(
                egui::vec2(width * 0.34, 18.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.add(egui::Label::new(title).truncate());
                },
            );
            ui.add(egui::Label::new(muted(p, profile.summary(providers))).truncate());
        });
        ui.add_space(4.0);
        if let Some(notes) = profile.notes.as_deref().filter(|s| !s.is_empty()) {
            ui.add(egui::Label::new(single_line_summary(notes, 120)).truncate());
        }
        if let Some(prompt) = profile.system_prompt.as_deref().filter(|s| !s.is_empty()) {
            ui.add(egui::Label::new(muted(p, format!("Prompt · {}", single_line_summary(prompt, 100)))).truncate());
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let edit = TextButton::new(ButtonKind::Secondary, "Edit").show(ui, p).clicked();
            let copy = TextButton::new(ButtonKind::Ghost, "Duplicate").show(ui, p).clicked();
            if edit || copy {
                self.editor = Some(Editor::new(profile.clone(), copy));
                self.error = None;
            }
            if let Some((i, profiles)) = order.filter(|(_, entries)| entries.len() > 1) {
                let style = SelectStyle {
                    max_text_width: 80.0,
                    menu_width: 180.0,
                    ..Default::default()
                };
                select(ui, p, ("move_profile", &profile.id), "Move", style, |ui| {
                    for (label, icon, target) in [
                        ("Move up", Icon::ArrowUp, i.saturating_sub(1)),
                        ("Move down", Icon::ArrowDown, i + 1),
                        ("Move to top", Icon::CircleArrowUp, 0),
                    ] {
                        if target == i || target >= profiles.len() {
                            continue;
                        }
                        let row = MenuRow {
                            label,
                            icon: Some(icon),
                            ..Default::default()
                        };
                        if menu_row(ui, p, row).clicked() {
                            let mut next = profiles.to_vec();
                            let moved = next.remove(i);
                            next.insert(target, moved);
                            *patch = Some(json!({ "agentProfiles": next }));
                        }
                    }
                });
            }
            if TextButton::new(ButtonKind::GhostDanger, "Delete").show(ui, p).clicked() {
                self.removing = Some(profile.clone());
            }
        });
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        profiles: &[AgentProfile],
        providers: &[ProviderSnapshotEntry],
        controls: Option<&CachedProviderControls>,
    ) -> Option<Value> {
        crate::ui::settings::group_heading(
            ui,
            p,
            Icon::Bot,
            "Agent profiles",
            "Save launch settings and instructions for everyone on this daemon.",
        );
        if let Some(error) = &self.error {
            notice(ui, p, Icon::Info, Tone::Warning, error);
        }
        if self.saving {
            ui.label(muted(p, "Saving profile changes…"));
        }
        let mut patch = None;
        ui.add_enabled_ui(!self.saving, |ui| {
            card(ui, p, |ui| {
                if let Some(editor) = &mut self.editor {
                    ui.push_id(editor.draft.id.clone(), |ui| editor.fields(ui, p, providers, controls));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if TextButton::new(ButtonKind::Primary, "Save profile")
                            .show(ui, p)
                            .clicked()
                        {
                            let editor = self.editor.as_ref().unwrap();
                            match editor.value() {
                                Ok(value) => {
                                    patch = self.patch(profiles, editor.original.clone().as_ref(), Some(value))
                                }
                                Err(error) => self.error = Some(error),
                            }
                        }
                        if TextButton::new(ButtonKind::Secondary, "Cancel").show(ui, p).clicked() {
                            self.finish(None);
                        }
                    });
                    return;
                }
                if TextButton::new(ButtonKind::Secondary, "New profile")
                    .show(ui, p)
                    .clicked()
                {
                    let provider = providers.iter().find(|e| e.enabled != Some(false) && e.error.is_none());
                    let draft = AgentProfile {
                        provider: provider.map(|e| e.provider.clone()).unwrap_or_default(),
                        ..Default::default()
                    };
                    self.editor = Some(Editor::new(draft, false));
                    self.error = None;
                }
                if profiles.len() <= 4 {
                    for (index, profile) in profiles.iter().enumerate() {
                        ui.push_id(index, |ui| {
                            self.row(ui, p, profile, providers, Some((index, profiles)), &mut patch)
                        });
                    }
                } else {
                    ui.add_space(8.0);
                    crate::ui::widgets::search_field(
                        ui,
                        p,
                        "find_profiles",
                        &mut self.query,
                        "Filter profiles",
                        ui.available_width(),
                    );
                    let query = self.query.trim().to_lowercase();
                    let filtered = (!query.is_empty()).then(|| {
                        profiles
                            .iter()
                            .filter(|profile| {
                                profile.name.to_lowercase().contains(&query)
                                    || profile.provider.to_lowercase().contains(&query)
                            })
                            .collect::<Vec<_>>()
                    });
                    let count = filtered.as_ref().map_or(profiles.len(), Vec::len);
                    if count == 0 {
                        ui.label(muted(p, "No matching profiles"));
                    }
                    let row = crate::theme::ui_row(128.0);
                    egui::ScrollArea::vertical()
                        .id_salt("profile_list")
                        .max_height(row * 3.5)
                        .show_rows(ui, row, count, |ui, visible| {
                            for i in visible {
                                let profile = filtered.as_ref().map_or(&profiles[i], |list| list[i]);
                                ui.push_id(i, |ui| {
                                    ui.set_min_height(row);
                                    let order = filtered.is_none().then_some((i, profiles));
                                    self.row(ui, p, profile, providers, order, &mut patch);
                                });
                            }
                        });
                }
            });
        });
        if let Some(profile) = &self.removing {
            let content = |ui: &mut Ui| {
                ui.label(format!(
                    "Remove “{}” from this daemon? Existing agents keep their settings.",
                    profile.name
                ));
            };
            let confirm = TextButton::new(ButtonKind::Danger, "Delete profile");
            if let Some(accepted) = confirm_dialog(
                ui.ctx(),
                p,
                "remove_profile",
                420.0,
                "Delete agent profile?",
                content,
                confirm,
            ) {
                let original = self.removing.take();
                if accepted {
                    patch = self.patch(profiles, original.as_ref(), None);
                }
            }
        }
        patch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_creation_edits_and_conflicts_keep_typed_fields() {
        let mut editor = Editor::new(
            AgentProfile {
                provider: "local".into(),
                ..Default::default()
            },
            false,
        );
        assert!(editor.value().is_err());
        editor.draft.name = " Review ".into();
        editor.draft.system_prompt = Some("  ".into());
        editor.options = "[".into();
        assert!(editor.value().is_err());
        editor.options = "{}".into();
        let value = editor.value().unwrap();
        let mut profiles = Profiles::default();
        let patch = profiles.patch(&[], None, Some(value.clone())).unwrap();
        let row = &patch["agentProfiles"][0];
        assert_eq!(row["name"], "Review");
        assert_eq!(row["systemPrompt"], "");
        assert_eq!(row["options"], json!({}));
        assert!(!value.id.is_empty());
        assert!(profiles.patch(&[], Some(&value), Some(value.clone())).is_none());
        assert!(profiles.error.is_some());
        assert_eq!(editor.draft.name, " Review ");
    }
}
