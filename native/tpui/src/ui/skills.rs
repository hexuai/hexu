use crate::browser::{open_external_file, open_external_url};
use crate::icons::Icon;
use crate::skills::{Action, CLI_VERSION, Filter, Inventory, Skill, Status};
use crate::state::{AppState, home_relative};
use crate::theme::{Palette, ui_font};
use crate::ui::plugins::{PAGE_WIDTH, list_card};
use crate::ui::widgets::{
    ButtonKind, TextButton, empty_state, muted, page, page_header, search_field,
};
use egui::{RichText, Ui};
use fastframe_fonts::Weight;

pub fn show(ui: &mut Ui, state: &mut AppState) {
    let workspace = state
        .sees_processes()
        .then(|| {
            let workspace = state
                .workspaces
                .get(state.selected_workspace_id.as_ref()?)?;
            workspace
                .workspace_directory
                .as_ref()
                .or(workspace.project_root_path.as_ref())
                .map(std::path::PathBuf::from)
        })
        .flatten();
    let library = &mut state.skills;
    library.sync(ui.ctx(), workspace);
    library.load_usage();
    let p = state.palette;
    let mut error = None;
    page(ui, "skills_library", PAGE_WIDTH, |ui| {
        let busy = library.busy();
        let total = library.inventory.skills.len();
        let updates = library.inventory.update_count();
        let unavailable = library
            .inventory
            .skills
            .iter()
            .filter(|skill| skill.status == Status::Unavailable)
            .count();
        let subtitle = if busy {
            if library.applying {
                "Applying skill changes…"
            } else if library.checking {
                "Checking sources for updates…"
            } else {
                "Scanning skill folders…"
            }
            .into()
        } else {
            let installed = crate::state::plural(total, "skill");
            if unavailable > 0 {
                format!("{installed} installed on this device · {unavailable} couldn’t be verified")
            } else {
                format!("{installed} installed on this device")
            }
        };
        page_header(ui, &p, "Skills", &subtitle, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                if TextButton::new(ButtonKind::Secondary, "Check updates")
                    .icon(Icon::RefreshCw)
                    .show(ui, &p)
                    .clicked()
                {
                    library.refresh(ui.ctx(), true);
                }
                if TextButton::new(ButtonKind::Secondary, "Rescan")
                    .show(ui, &p)
                    .clicked()
                {
                    library.refresh(ui.ctx(), false);
                }
            });
        });
        if let Some(notice) = &library.inventory.notice {
            ui.label(notice);
        }
        for warning in &library.inventory.warnings {
            ui.label(muted(&p, warning));
        }
        let inventory = &library.inventory;
        let issues =
            inventory.broken_links.len() + inventory.unmatched.len() + inventory.duplicates.len();
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut library.filter, Filter::All, format!("All  {total}"));
            ui.selectable_value(
                &mut library.filter,
                Filter::Updates,
                format!("Updates  {updates}"),
            );
            ui.selectable_value(
                &mut library.filter,
                Filter::Hygiene,
                format!("Hygiene  {issues}"),
            );
        });
        ui.add_space(10.0);
        if library.filter == Filter::Hygiene {
            show_hygiene(ui, &p, inventory, busy, &mut library.pending, &mut error);
            return;
        }
        let width = ui.available_width();
        search_field(
            ui,
            &p,
            "skills_search",
            &mut library.query,
            "Search skills, sources, paths",
            width,
        );
        ui.checkbox(&mut library.recent_first, "Recently used first");
        ui.add_space(8.0);
        let query = library.query.trim().to_lowercase();
        let mut shown: Vec<_> = inventory
            .skills
            .iter()
            .filter(|skill| {
                (library.filter != Filter::Updates || skill.status == Status::Update)
                    && (query.is_empty() || matches_query(skill, &query))
            })
            .collect();
        if library.recent_first {
            shown.sort_by_cached_key(|skill| {
                std::cmp::Reverse(
                    library
                        .usage
                        .get(&skill.file)
                        .and_then(|timestamp| timestamp.parse::<jiff::Timestamp>().ok()),
                )
            });
        }
        if shown.is_empty() {
            let (title, detail) = if busy {
                (
                    "Loading skills",
                    "The list will refresh when the scan finishes.",
                )
            } else if library.filter == Filter::Updates && updates == 0 {
                let detail = if library.checking {
                    "Verified updates appear here."
                } else {
                    "Check updates to compare tracked skills with their sources."
                };
                ("No updates to show", detail)
            } else if total == 0 {
                (
                    "No installed skills found",
                    "Rescan after adding skills to an agent folder.",
                )
            } else {
                (
                    "No matching skills",
                    "Try a different name, source, or path.",
                )
            };
            empty_state(ui, &p, Icon::Blocks, title, detail, None);
        } else {
            list_card(ui, &p, |ui| {
                for (index, skill) in shown.into_iter().enumerate() {
                    if index > 0 {
                        ui.separator();
                    }
                    show_skill(
                        ui,
                        &p,
                        skill,
                        library.usage.get(&skill.file).map(String::as_str),
                        &mut error,
                    );
                    if let Some(update) = &skill.update {
                        ui.add_enabled_ui(!busy, |ui| {
                            let label = if skill.status == Status::Update {
                                "Install update"
                            } else {
                                "Update skill"
                            };
                            if TextButton::new(ButtonKind::Secondary, label)
                                .show(ui, &p)
                                .clicked()
                            {
                                library.pending = Some(Action::Update(update.clone()));
                            }
                        });
                    }
                }
            });
        }
    });
    if let Some(action) = library.pending.clone() {
        let response = egui::Modal::new(egui::Id::unique("skills_confirm")).show(ui.ctx(), |ui| {
            let (title, detail, button) = match &action {
                Action::Update(update) => (
                    "Update skill", format!(
                        "Update {} from {} in {} scope? The skills manager may replace local edits. If the CLI is missing, this runs skills {CLI_VERSION} via npm.",
                        update.name, update.source(), update.scope(),
                    ), "Update",
                ),
                Action::Unlink(link) => (
                    "Remove broken link", format!("Remove the link at {}?", home_relative(&link.path)), "Remove link",
                ),
            };
            ui.heading(title);
            ui.set_max_width(380.0);
            ui.label(detail);
            ui.horizontal(|ui| (ui.button("Cancel").clicked(), ui.button(button).clicked())).inner
        });
        let (cancel, apply) = response.inner;
        if cancel || apply || response.should_close() {
            library.pending = None;
        }
        if apply {
            library.apply(ui.ctx(), action);
        }
    }
    if let Some(error) = error {
        state.show_toast(error);
    }
}

fn show_hygiene(
    ui: &mut Ui,
    p: &Palette,
    inventory: &Inventory,
    busy: bool,
    pending: &mut Option<Action>,
    error: &mut Option<String>,
) {
    if inventory.broken_links.is_empty()
        && inventory.unmatched.is_empty()
        && inventory.duplicates.is_empty()
    {
        let title = if busy {
            "Scanning skill folders…"
        } else {
            "No hygiene issues found"
        };
        empty_state(ui, p, Icon::Blocks, title, "", None);
        return;
    }
    if !inventory.broken_links.is_empty() {
        ui.heading("Broken links");
        list_card(ui, p, |ui| {
            for link in &inventory.broken_links {
                ui.horizontal_wrapped(|ui| {
                    ui.label(home_relative(&link.path));
                    ui.label(muted(p, format!("→ {}", link.target.display())));
                    if ui
                        .add_enabled(!busy, egui::Button::new("Remove link"))
                        .clicked()
                    {
                        *pending = Some(Action::Unlink(link.clone()));
                    }
                });
            }
        });
    }
    if !inventory.unmatched.is_empty() {
        ui.heading("Lock records without a discovered install");
        list_card(ui, p, |ui| {
            for (name, lock) in &inventory.unmatched {
                ui.horizontal_wrapped(|ui| {
                    ui.label(name);
                    if ui.link(home_relative(lock)).clicked()
                        && let Err(reason) = open_external_file(lock)
                    {
                        *error = Some(reason);
                    }
                });
            }
        });
    }
    if !inventory.duplicates.is_empty() {
        ui.heading("Separate installs with the same name");
        list_card(ui, p, |ui| {
            for name in &inventory.duplicates {
                ui.label(name);
                for skill in inventory.skills.iter().filter(|skill| skill.name == *name) {
                    ui.label(muted(p, home_relative(&skill.file)));
                }
            }
        });
    }
}

fn matches_query(skill: &Skill, query: &str) -> bool {
    let matches = |text: &str| text.to_lowercase().contains(query);
    matches(&skill.name)
        || matches(&skill.description)
        || matches(&skill.file.to_string_lossy())
        || skill
            .source
            .as_ref()
            .is_some_and(|source| matches(&source.source) || matches(&source.source_type))
        || skill
            .locations
            .iter()
            .any(|(path, _)| matches(&path.to_string_lossy()))
}

fn show_skill(
    ui: &mut Ui,
    p: &Palette,
    skill: &Skill,
    last_used: Option<&str>,
    error: &mut Option<String>,
) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::CollapsingHeader::new(
                RichText::new(&skill.name)
                    .font(ui_font(Weight::SemiBold, 14.0))
                    .color(p.foreground),
            )
            .id_salt(&skill.file)
            .show(ui, |ui| {
                if !skill.description.is_empty() {
                    ui.label(&skill.description);
                }
                if let Some(source) = &skill.source {
                    if !source.updated_at.is_empty() {
                        ui.label(muted(
                            p,
                            format!("Installed revision recorded {}", source.updated_at),
                        ));
                    }
                    if let Some(url) = source.url()
                        && ui.link("Open source").clicked()
                        && let Err(reason) = open_external_url(url.as_str())
                    {
                        *error = Some(reason);
                    }
                }
                ui.label(muted(p, "Installed locations"));
                for (location, project) in &skill.locations {
                    let path = home_relative(location);
                    let scope = if *project { "Workspace" } else { "User" };
                    ui.label(muted(p, format!("{scope} · {path}")));
                }
                if skill
                    .locations
                    .iter()
                    .all(|(path, _)| path.join("SKILL.md") != skill.file)
                {
                    ui.label(muted(p, format!("Target · {}", home_relative(&skill.file))));
                }
                if ui.link("Open SKILL.md").clicked()
                    && let Err(reason) = open_external_file(&skill.file)
                {
                    *error = Some(reason);
                }
            });
            ui.horizontal_wrapped(|ui| {
                let origin = skill
                    .source
                    .as_ref()
                    .map(|source| {
                        if source.source.is_empty() {
                            source.source_type.as_str()
                        } else {
                            &source.source
                        }
                    })
                    .filter(|origin| !origin.is_empty())
                    .unwrap_or("Local files");
                ui.label(muted(p, origin));
                if !skill.version.is_empty() {
                    ui.label(muted(p, format!("· {}", skill.version)));
                }
                let color = if skill.status == Status::Update {
                    p.status_warning
                } else {
                    p.foreground_muted
                };
                ui.label(RichText::new(format!("· {}", skill.status.label())).color(color));
                let last = last_used.and_then(|value| value.get(..10));
                let usage = last.map_or_else(
                    || "· Use not observed".into(),
                    |day| format!("· Last used {day}"),
                );
                ui.label(muted(p, usage))
                    .on_hover_text("Based on successful SKILL.md reads in local agent history.");
            });
        });
}
