use crate::browser::{open_external_file, open_external_url};
use crate::icons::Icon;
use crate::skills::{Action, CLI_VERSION, Filter, Inventory, Library, Skill, SkillStats, Status, UsageOrder, UsagePeriod};
use crate::state::{AppState, home_relative, plural};
use crate::theme::{Palette, ui_font, ui_row};
use crate::ui::plugins::{PAGE_WIDTH, list_card};
use crate::ui::settings::setting_row;
use crate::ui::widgets::{
    ButtonKind, CONTROL_HEIGHT, IconButton, TextButton, Tone, badge, cached_no_wrap_galley, confirm_dialog, empty_state,
    first_baseline, fold_icon, hairline, muted, notice, page, page_header, paint_hover, paint_icon,
    paint_truncated_text, search_field, segmented_control, selected_fill, tooltip,
};
use egui::{Align, Color32, Layout, RichText, Stroke, TextWrapMode, Ui, Vec2};
use fastframe_fonts::Weight;
use std::collections::HashMap;
use std::path::PathBuf;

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
    let mut open_session = None;
    let now = state.frame_now_secs;
    let agents = &state.agents;
    page(ui, "skills_library", PAGE_WIDTH, |ui| {
        let busy = library.busy();
        let total = library.inventory.unique_name_count;
        let updates = library.inventory.update_count();
        let unavailable = library.inventory.unavailable_count;
        let subtitle = if library.applying {
            "Applying skill changes"
        } else if busy && library.checking {
            "Checking sources for updates"
        } else if busy {
            "Scanning skill folders"
        } else {
            "Review installed skills and check for updates on this device."
        };
        page_header(ui, &p, "Skills", subtitle, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                let check =
                    TextButton::new(ButtonKind::Primary, "Check for updates").icon(Icon::RefreshCw);
                let check = if busy && library.checking && !library.applying {
                    check.busy()
                } else {
                    check
                };
                if check.show(ui, &p).clicked() {
                    library.refresh(ui.ctx(), true);
                }
                if IconButton::new(Icon::FolderOpen, "Rescan skill folders")
                    .show(ui, &p)
                    .clicked()
                {
                    library.refresh(ui.ctx(), false);
                }
            });
        });

        let issues = library.inventory.broken_links.len()
            + library.inventory.unmatched.len()
            + library.inventory.duplicates.len();
        library.filter = overview(ui, &p, library.filter, total, updates, issues);
        ui.add_space(16.0);

        if let Some(message) = &library.inventory.notice {
            notice(ui, &p, Icon::CircleDot, Tone::Neutral, message);
            ui.add_space(8.0);
        }
        for warning in &library.inventory.warnings {
            notice(ui, &p, Icon::CircleAlert, Tone::Warning, warning);
            ui.add_space(8.0);
        }
        if library.filter == Filter::Usage {
            open_session = show_usage(ui, &p, library, now, agents);
            return;
        }
        if library.filter == Filter::Hygiene {
            library.ensure_consolidations(ui.ctx());
            let busy = library.busy();
            show_hygiene(
                ui,
                &p,
                &library.inventory,
                busy,
                &mut library.pending,
                &mut error,
            );
            return;
        }
        if library.filter == Filter::Updates && unavailable > 0 && !busy {
            notice(
                ui,
                &p,
                Icon::CircleAlert,
                Tone::Warning,
                &format!(
                    "Couldn't verify {}.",
                    plural(unavailable, "skill")
                ),
            );
            ui.add_space(10.0);
        }
        let width = ui.available_width();
        let inline = width >= ui_row(480.0);
        let search = |ui: &mut Ui, query: &mut String| {
            let hint = "Search skills, sources, paths";
            search_field(ui, &p, "skills_search", query, hint, ui.available_width());
        };
        let orders = [(false, "Name"), (true, "Last used")];
        let mut order = None;
        if inline {
            let row = Vec2::new(width, ui_row(CONTROL_HEIGHT));
            ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                order = segmented_control(ui, &p, &orders, library.recent_first);
                search(ui, &mut library.query);
            });
        } else {
            search(ui, &mut library.query);
            ui.add_space(8.0);
            order = segmented_control(ui, &p, &orders, library.recent_first);
        }
        library.recent_first = order.unwrap_or(library.recent_first);
        ui.add_space(12.0);
        let query = library.query_lower().to_owned();
        let inventory = &library.inventory;
        let mut shown: Vec<_> = inventory
            .skills
            .iter()
            .enumerate()
            .filter(|(index, skill)| {
                (library.filter != Filter::Updates || skill.status == Status::Update)
                    && (query.is_empty() || library.search_haystack(*index).contains(&query))
            })
            .map(|(_, skill)| skill)
            .collect();
        if library.recent_first {
            shown.sort_by_cached_key(|skill| {
                std::cmp::Reverse(library.usage_timestamp(&skill.file))
            });
        }
        let mut groups: Vec<Vec<&Skill>> = Vec::new();
        let mut by_name = HashMap::new();
        for skill in shown {
            if library.filter == Filter::All {
                let index = *by_name.entry(&skill.name).or_insert(groups.len());
                if let Some(group) = groups.get_mut(index) {
                    group.push(skill);
                    continue;
                }
            }
            groups.push(vec![skill]);
        }
        if groups.is_empty() {
            let (title, detail) = if busy {
                (
                    "Loading skills",
                    "The list will refresh when the scan finishes.",
                )
            } else if library.filter == Filter::Updates && updates == 0 {
                let detail = if library.checking {
                    "Verified updates appear here."
                } else {
                    "Check for updates to compare tracked skills with their sources."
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
            let updates = library.filter == Filter::Updates && updates == 0 && !busy;
            let icon = if updates { Icon::CircleArrowUp } else { Icon::Blocks };
            empty_state(ui, &p, icon, title, detail, None);
        } else if ui.available_width() >= ui_row(680.0) {
            let view = if library.filter == Filter::Updates {
                "updates"
            } else {
                "library"
            };
            let selected = show_browser(ui, &p, view, &groups, &library.usage, busy, &mut error);
            if let Some(update) = selected.and_then(|skill| skill.update.clone()) {
                library.pending = Some(Action::Update(update));
            }
        } else {
            list_card(ui, &p, |ui| {
                for (index, group) in groups.iter().enumerate() {
                    let skill = group[0];
                    if index > 0 {
                        hairline(ui, &p);
                    }
                    if let Some(update) = show_skill(
                        ui,
                        &p,
                        group,
                        library.usage.get(&skill.file).map(String::as_str),
                        busy,
                        &mut error,
                    )
                    .and_then(|skill| skill.update.as_ref())
                    {
                        library.pending = Some(Action::Update(update.clone()));
                    }
                }
            });
        }
    });
    if let Some(action) = library.pending.clone() {
        let (title, detail, button) = match &action {
            Action::Update(update) => (
                "Update skill", format!(
                    "Update {} from {} in {} scope? The skills manager may replace local edits. If the CLI is missing, this runs skills {CLI_VERSION} via npm.",
                    update.name, update.source(), update.scope(),
                ), "Update",
            ),
            Action::Consolidate(copy) => (
                "Replace copy with symlink", format!(
                    "Replace {} with a directory symlink to {}? Edits through either path will affect the same files.",
                    home_relative(&copy.path), home_relative(&copy.target),
                ), "Create symlink",
            ),
            Action::Unlink(link) => (
                "Remove broken link", format!("Remove the link at {}?", home_relative(&link.path)), "Remove link",
            ),
        };
        let kind = if matches!(action, Action::Unlink(_)) { ButtonKind::Danger } else { ButtonKind::Primary };
        let text = |ui: &mut Ui| {
            ui.add(egui::Label::new(muted(&p, detail)).wrap());
        };
        let answer = confirm_dialog(ui.ctx(), &p, "skills_confirm", 420.0, title, text, TextButton::new(kind, button));
        if answer.is_some() {
            library.pending = None;
        }
        if answer == Some(true) {
            library.apply(ui.ctx(), action);
        }
    }
    if let Some(error) = error {
        state.show_toast(error);
    }
    if let Some(agent) = open_session {
        state.select_agent(agent);
    }
}

fn overview(
    ui: &mut Ui,
    p: &Palette,
    current: Filter,
    total: usize,
    updates: usize,
    issues: usize,
) -> Filter {
    let width = ui.available_width();
    if width < ui_row(650.0) {
        let library = format!("Library {total}");
        let updates = format!("Updates {updates}");
        let hygiene = format!("Hygiene {issues}");
        return segmented_control(
            ui,
            p,
            &[
                (Filter::All, &library),
                (Filter::Updates, &updates),
                (Filter::Hygiene, &hygiene),
                (Filter::Usage, "Usage"),
            ],
            current,
        )
        .unwrap_or(current);
    }
    let mut next = current;
    ui.horizontal(|ui| {
        let gap = 12.0;
        ui.spacing_mut().item_spacing.x = gap;
        let card_width = ((width - 3.0 * gap) / 4.0).floor();
        let last_width = width - 3.0 * (card_width + gap);
        for (filter, icon, label, count, tone) in [
            (Filter::All, Icon::Blocks, "Library", Some(total), Tone::Accent),
            (
                Filter::Updates,
                Icon::CircleArrowUp,
                "Updates",
                Some(updates),
                Tone::Info,
            ),
            (
                Filter::Hygiene,
                Icon::Wrench,
                "Hygiene",
                Some(issues),
                Tone::Warning,
            ),
            (Filter::Usage, Icon::ChartColumn, "Usage", None, Tone::Accent),
        ] {
            let active = current == filter;
            let color = if active || (filter != Filter::All && count.is_some_and(|count| count > 0)) {
                tone.color(p)
            } else {
                p.foreground_muted
            };
            let card_width = if filter == Filter::Usage { last_width } else { card_width };
            let size = Vec2::new(card_width, ui_row(56.0));
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
            let name = count.map_or_else(|| label.to_owned(), |count| format!("{label}, {count}"));
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), active, &name)
            });
            let edge = if response.has_focus() {
                p.border_focus
            } else if active || response.hovered() {
                p.border_accent
            } else {
                p.border
            };
            ui.painter().rect(
                rect,
                8,
                if active { p.surface_selected } else { p.surface1 },
                Stroke::new(1.0, edge),
                egui::StrokeKind::Inside,
            );
            let cy = rect.center().y;
            paint_icon(ui, icon, egui::pos2(rect.left() + 24.0, cy), 18.0, color);
            let left = rect.left() + 44.0;
            let font = ui_font(Weight::Medium, 13.0);
            let label = cached_no_wrap_galley(ui.painter(), label, font, p.foreground_muted);
            let (label_x, label_y) = if let Some(count) = count {
                let font = ui_font(Weight::SemiBold, 20.0);
                let figure = cached_no_wrap_galley(ui.painter(), &count.to_string(), font, p.foreground);
                let top = cy - figure.size().y * 0.5;
                let baseline = top + first_baseline(&figure);
                let after = left + figure.size().x + 7.0;
                ui.painter().galley(egui::pos2(left, top), figure, p.foreground);
                (after, baseline - first_baseline(&label))
            } else {
                (left, cy - label.size().y * 0.5)
            };
            ui.painter().galley(egui::pos2(label_x, label_y), label, p.foreground_muted);
            if response.clicked() {
                next = filter;
            }
        }
    });
    next
}

fn show_usage(
    ui: &mut Ui,
    p: &Palette,
    library: &mut Library,
    now: i64,
    agents: &HashMap<String, crate::state::AgentEntry>,
) -> Option<String> {
    let total = library.inventory.unique_name_count;
    if total == 0 {
        let title = if library.busy() {
            "Scanning skill folders…"
        } else {
            "No installed skills found"
        };
        empty_state(ui, p, Icon::ChartColumn, title, "", None);
        return None;
    }

    let order = library.usage_order;
    let choices = [
        (UsageOrder::MostRead, "Most read"),
        (UsageOrder::Unused, "Unused"),
        (UsageOrder::Largest, "Largest"),
        (UsageOrder::Recent, "Recent"),
    ];
    if let Some(order) = segmented_control(ui, p, &choices, order) {
        library.set_usage_order(order);
        if order == UsageOrder::Unused {
            library.set_usage_period(UsagePeriod::All, now);
        }
    }
    ui.add_space(8.0);
    let periods = [
        (UsagePeriod::All, "All time"),
        (UsagePeriod::Days7, "7 days"),
        (UsagePeriod::Days30, "30 days"),
        (UsagePeriod::Days90, "90 days"),
        (UsagePeriod::Dormant, "Dormant"),
    ];
    let period = segmented_control(ui, p, &periods, library.usage_period)
        .unwrap_or(library.usage_period);
    if period != UsagePeriod::All && library.usage_order == UsageOrder::Unused {
        library.set_usage_order(UsageOrder::MostRead);
    }
    library.set_usage_period(period, now);
    if period != UsagePeriod::All {
        crate::pane::changes_in(86_400 - now.rem_euclid(86_400));
    }
    ui.add_space(8.0);
    search_field(
        ui,
        p,
        "skills_usage_search",
        &mut library.query,
        "Search skills, sources, paths",
        ui.available_width(),
    );
    let order = library.usage_order;
    let searching = !library.query.trim().is_empty();
    let stats = library.stats();
    let read_count = plural(stats.reads, "observed read");
    let read_count = match period {
        UsagePeriod::Days7 | UsagePeriod::Days30 | UsagePeriod::Days90 => {
            format!("{read_count} in range")
        }
        _ => read_count,
    };
    ui.add_space(6.0);
    ui.label(
        RichText::new(format!(
            "{} used · {} unused · {}",
            stats.used,
            total.saturating_sub(stats.used),
            read_count,
        ))
        .font(ui_font(Weight::SemiBold, 15.0))
        .color(p.foreground),
    );
    if stats.sized_skills > 0 {
        let mut footprint = format!(
            "~{} instruction tokens · ~{} in unused skills",
            stats.instruction_tokens, stats.unused_instruction_tokens,
        );
        if stats.sized_skills < total {
            footprint.push_str(&format!(" · sizes available for {} of {total}", stats.sized_skills));
        }
        ui.label(muted(p, footprint));
    }
    ui.label(muted(
        p,
        "Usage covers successful SKILL.md reads seen in local agent history. Token estimates use the largest installed copy at about four bytes per token.",
    ));
    if let Some((first, last)) = stats.first_detailed_read.zip(stats.last_detailed_read) {
        ui.label(muted(p, format!("Read history observed {} to {} (UTC)", usage_date(first), usage_date(last))));
    } else {
        ui.label(muted(p, "No dated read history recorded yet"));
    }
    if period == UsagePeriod::Dormant {
        ui.label(muted(p, "Previously read, with no observed read in the last 30 days"));
    }
    ui.add_space(8.0);

    if stats.rows.is_empty() {
        let title = if searching {
            "No matching skills in this view"
        } else if order == UsageOrder::Unused {
            "Every installed skill has an observed read"
        } else if period == UsagePeriod::Dormant {
            "No dormant skills"
        } else {
            "No reads observed in this range"
        };
        empty_state(ui, p, Icon::ChartColumn, title, "", None);
        return None;
    }
    let selection_id = ui.scope_id().with("skill_usage_selection");
    let mut selected = ui.ctx().data(|data| data.get_temp::<String>(selection_id));
    let mut reveal_details = false;
    let viewport = (ui.clip_rect().bottom() - ui.cursor().top() - 44.0).max(ui_row(200.0));
    list_card(ui, p, |ui| {
        egui::ScrollArea::vertical()
            .id_salt(("skills_usage", order, period))
            .max_height(viewport)
            .auto_shrink([false, true])
            .show_rows(ui, ui_row(70.0), stats.rows.len(), |ui, rows| {
                for index in rows {
                    let row = &stats.rows[index];
                    let tokens = row.instruction_tokens.map_or_else(
                        || "Token size unavailable".to_owned(),
                        |tokens| format!("~{tokens} instruction tokens"),
                    );
                    let last = row.last_read.map_or_else(
                        || "No observed reads".to_owned(),
                        |last| {
                            let date = last.to_zoned_datetime(jiff::tz::TimeZone::UTC).date();
                            format!("Last read {date}")
                        },
                    );
                    let detail = format!("{} · {tokens} · {last}", plural(row.reads, "read"));
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), ui_row(70.0)),
                        Layout::top_down(Align::Min),
                        |ui| {
                            egui::Frame::new()
                                .inner_margin(egui::Margin::symmetric(12, 4))
                                .show(ui, |ui| {
                                    let expanded = selected.as_deref() == Some(row.name.as_str());
                                    let button = egui::Button::new(
                                        RichText::new(&row.name)
                                            .font(ui_font(Weight::SemiBold, 14.0))
                                            .color(p.foreground),
                                    )
                                    .truncate()
                                    .selected(expanded)
                                    .min_size(Vec2::new(0.0, ui_row(CONTROL_HEIGHT)));
                                    if ui.add(button).clicked() {
                                        selected = if expanded {
                                            None
                                        } else {
                                            Some(row.name.clone())
                                        };
                                        reveal_details = selected.is_some();
                                        ui.ctx().data_mut(|data| {
                                            if let Some(name) = &selected {
                                                data.insert_temp(selection_id, name.clone());
                                            } else {
                                                data.remove::<String>(selection_id);
                                            }
                                        });
                                    }
                                    let counts = format!("{} · {} · {tokens}",
                                        plural(row.reads, "read"), plural(row.session_count(), "known session"));
                                    let label = ui.add(egui::Label::new(muted(p, counts)).truncate());
                                    tooltip(label, p, &detail, None);
                                    ui.add(egui::Label::new(muted(p, last)).truncate());
                                });
                        },
                    );
                }
            });
    });
    let skill = stats.skill(selected.as_deref()?)?;
    if reveal_details {
        ui.scroll_to_cursor(Some(Align::Min));
    }
    show_usage_details(ui, p, skill, agents)
}

fn usage_date(at: i64) -> String {
    jiff::Timestamp::from_second(at)
        .map(|at| at.to_zoned_datetime(jiff::tz::TimeZone::UTC).date().to_string())
        .unwrap_or_default()
}

fn show_usage_details(
    ui: &mut Ui,
    p: &Palette,
    skill: &SkillStats,
    agents: &HashMap<String, crate::state::AgentEntry>,
) -> Option<String> {
    ui.add_space(12.0);
    ui.label(RichText::new(&skill.name).font(ui_font(Weight::SemiBold, 15.0)));
    if skill.reads_with_output > 0 {
        ui.label(muted(p, format!(
            "~{} captured output tokens from {} of {} reads",
            skill.output_tokens, skill.reads_with_output, skill.reads,
        )));
    } else {
        ui.label(muted(p, "No captured read output"));
    }
    for (heading, counts) in [
        ("Reads by project", &skill.projects),
        ("Reads by provider", &skill.providers),
    ] {
        egui::CollapsingHeader::new(heading).id_salt((&skill.name, heading)).show(ui, |ui| {
            if counts.is_empty() {
                ui.label(muted(p, "No attribution recorded"));
            }
            for (label, count) in counts {
                ui.label(format!("{label} · {}", plural(*count, "read")));
            }
        });
    }
    ui.label(RichText::new("Recent reads").font(ui_font(Weight::SemiBold, 13.0)));
    if skill.recent.is_empty() {
        ui.label(muted(p, "No dated reads recorded"));
    }
    let mut open_session = None;
    for read in &skill.recent {
        ui.horizontal_wrapped(|ui| {
            let captured = read.output_tokens.map(|tokens| format!("~{tokens} output tokens"));
            let date = jiff::Timestamp::from_second(read.at).map(|at| at.to_string()).unwrap_or_default();
            let detail = [Some(date.as_str()), read.project.as_deref(), read.provider.as_deref(), captured.as_deref()]
                .into_iter().flatten().collect::<Vec<_>>().join(" · ");
            ui.label(muted(p, detail));
            if let Some(entry) = agents.get(&read.agent) {
                let button = egui::Button::new(entry.snapshot.display_title()).truncate();
                if ui.add(button).clicked() {
                    open_session = Some(read.agent.clone());
                }
            } else {
                ui.label(muted(p, "Session unavailable"));
            }
        });
    }
    open_session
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
            "Scanning skill folders"
        } else {
            "No hygiene issues found"
        };
        empty_state(ui, p, Icon::Blocks, title, "", None);
        return;
    }
    if !inventory.broken_links.is_empty() {
        hygiene_heading(
            ui,
            p,
            "Broken links",
            inventory.broken_links.len(),
            Tone::Warning,
        );
        list_card(ui, p, |ui| {
            for (index, link) in inventory.broken_links.iter().enumerate() {
                if index > 0 {
                    hairline(ui, p);
                }
                hygiene_row(ui, |ui| {
                    let target = format!("Leads to {}, which is gone", link.target.display());
                    setting_row(ui, p, &home_relative(&link.path), &target, |ui| {
                        let button = TextButton::new(ButtonKind::Danger, "Remove link");
                        if ui.add_enabled_ui(!busy, |ui| button.show(ui, p).clicked()).inner {
                            *pending = Some(Action::Unlink(link.clone()));
                        }
                    });
                });
            }
        });
        ui.add_space(14.0);
    }
    if !inventory.unmatched.is_empty() {
        hygiene_heading(
            ui,
            p,
            "Unmatched lock records",
            inventory.unmatched.len(),
            Tone::Neutral,
        );
        list_card(ui, p, |ui| {
            for (index, (name, lock)) in inventory.unmatched.iter().enumerate() {
                if index > 0 {
                    hairline(ui, p);
                }
                hygiene_row(ui, |ui| {
                    setting_row(ui, p, name, &home_relative(lock), |ui| {
                        if TextButton::new(ButtonKind::Secondary, "Open lockfile").show(ui, p).clicked()
                            && let Err(reason) = open_external_file(lock)
                        {
                            *error = Some(reason);
                        }
                    });
                });
            }
        });
        ui.add_space(14.0);
    }
    if !inventory.duplicates.is_empty() {
        hygiene_heading(
            ui,
            p,
            "Duplicate names",
            inventory.duplicates.len(),
            Tone::Neutral,
        );
        list_card(ui, p, |ui| {
            for (index, name) in inventory.duplicates.iter().enumerate() {
                if index > 0 {
                    hairline(ui, p);
                }
                let copies: Vec<_> = inventory.skills.iter().filter(|skill| skill.name == *name).collect();
                hygiene_row(ui, |ui| {
                    ui.label(muted(p, format!("{name} · {}", plural(copies.len(), "folder"))));
                    for skill in copies {
                        show_copy(ui, p, inventory, skill, busy, pending);
                    }
                });
            }
        });
    }
}

/// One of the folders that hold a skill of the same name.
fn show_copy(
    ui: &mut Ui,
    p: &Palette,
    inventory: &Inventory,
    skill: &Skill,
    busy: bool,
    pending: &mut Option<Action>,
) {
    let same = inventory.consolidations.binary_search_by(|copy| copy.path.cmp(&skill.directory));
    let same = same.ok().and_then(|index| inventory.consolidations.get(index));
    let version = if skill.version.is_empty() {
        "No version".to_owned()
    } else {
        format!("Version {}", skill.version)
    };
    let detail = match same {
        Some(copy) => format!("{version} · identical to {}", home_relative(&copy.target)),
        None if !inventory.consolidations_ready => format!("{version} · checking for identical copies"),
        None => version,
    };
    setting_row(ui, p, &home_relative(&skill.directory), &detail, |ui| {
        let Some(copy) = same else {
            return;
        };
        let button = TextButton::new(ButtonKind::Secondary, "Replace with symlink");
        if ui.add_enabled_ui(!busy, |ui| button.show(ui, p).clicked()).inner {
            *pending = Some(Action::Consolidate(copy.clone()));
        }
    });
}

fn hygiene_heading(ui: &mut Ui, p: &Palette, title: &str, count: usize, tone: Tone) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .font(ui_font(Weight::SemiBold, 15.0))
                .color(p.foreground),
        );
        badge(ui, p, tone, &count.to_string());
    });
    ui.add_space(6.0);
}

fn hygiene_row(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(16, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            content(ui);
        });
}

fn show_browser<'a>(
    ui: &mut Ui,
    p: &Palette,
    view: &str,
    skills: &[Vec<&'a Skill>],
    usage: &std::collections::HashMap<PathBuf, String>,
    busy: bool,
    error: &mut Option<String>,
) -> Option<&'a Skill> {
    let selection_id = ui.scope_id().with(("selected_skill", view));
    let previous = ui.ctx().data(|data| data.get_temp::<PathBuf>(selection_id));
    let mut selected = skills
        .iter()
        .find(|group| Some(&group[0].directory) == previous.as_ref())
        .unwrap_or(&skills[0]);
    // Less the borders of the cards and the space that ends a page, so that only the list scrolls.
    let viewport = (ui.clip_rect().bottom() - ui.cursor().top() - 44.0).max(ui_row(250.0));
    let spacing = 12.0;
    let width = ui.available_width() - spacing;
    let left_width = (width * 0.54).floor();
    let right_width = width - left_width;
    let mut update = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = spacing;
        ui.allocate_ui_with_layout(
            Vec2::new(left_width, viewport),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(left_width);
                list_card(ui, p, |ui| {
                    let row_height = ui_row(48.0);
                    egui::ScrollArea::vertical()
                        .id_salt(("skills_browser", view))
                        .max_height(viewport)
                        .content_margin(egui::Margin::same(4))
                        .auto_shrink([false, false])
                        .show_rows(ui, row_height, skills.len(), |ui, rows| {
                            for row in rows {
                                let group = &skills[row];
                                let skill = group[0];
                                if skill_list_row(
                                    ui,
                                    p,
                                    skill,
                                    selected[0].directory == skill.directory,
                                    row_height,
                                ) {
                                    selected = group;
                                    ui.ctx().data_mut(|data| {
                                        data.insert_temp(selection_id, skill.directory.clone())
                                    });
                                }
                            }
                        });
                });
            },
        );
        let skill = selected[0];
        ui.allocate_ui_with_layout(
            Vec2::new(right_width, viewport),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(right_width);
                list_card(ui, p, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("skills_inspector", &skill.directory))
                        .max_height(viewport)
                        .show(ui, |ui| {
                            egui::Frame::new()
                                .inner_margin(egui::Margin::same(16))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 7.0;
                                    ui.label(
                                        RichText::new(&skill.name)
                                            .font(ui_font(Weight::SemiBold, 16.0))
                                            .color(p.foreground),
                                    );
                                    show_metadata(
                                        ui,
                                        p,
                                        skill,
                                        usage.get(&skill.file).map(String::as_str),
                                    );
                                    ui.add_space(4.0);
                                    hairline(ui, p);
                                    ui.add_space(4.0);
                                    update = show_group_details(ui, p, selected, busy, error);
                                });
                        });
                });
            },
        );
    });
    update
}

fn skill_list_row(ui: &mut Ui, p: &Palette, skill: &Skill, selected: bool, height: f32) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui
        .push_id(&skill.directory, |ui| {
            ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::click())
        })
        .inner;
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::RadioButton,
            ui.is_enabled(),
            selected,
            &skill.name,
        )
    });
    if selected {
        ui.painter().rect_filled(rect, 6, selected_fill(p));
    } else {
        let hot = response.hovered() || response.has_focus();
        paint_hover(ui, p, response.id, rect, egui::CornerRadius::same(6), hot);
    }
    // The same skill can be there once per agent, and then only the folder tells them apart.
    let folder = skill
        .locations
        .first()
        .and_then(|location| location.path.parent());
    let folder = folder.map(home_relative).unwrap_or_default();
    let meta = if skill.source.is_none() && !folder.is_empty() {
        folder
    } else if folder.is_empty() {
        format!("{} · {}", origin(skill), skill.status.label())
    } else {
        format!("{} · {} · {folder}", origin(skill), skill.status.label())
    };
    let x = rect.left() + 10.0;
    let offset = ui_row(9.0);
    paint_truncated_text(
        ui.painter(),
        x,
        rect.center().y - offset,
        width - 20.0,
        &skill.name,
        ui_font(Weight::Medium, 13.0),
        p.foreground,
    );
    paint_truncated_text(
        ui.painter(),
        x,
        rect.center().y + offset,
        width - 20.0,
        &meta,
        ui_font(Weight::Regular, 12.0),
        p.status_text(status_tone(skill.status).color(p), p.surface1),
    );
    tooltip(response, p, &skill.name, None).clicked()
}

fn origin(skill: &Skill) -> &str {
    skill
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
        .unwrap_or("Local files")
}

fn status_tone(status: Status) -> Tone {
    match status {
        Status::Update => Tone::Info,
        Status::Current => Tone::Success,
        Status::Unavailable => Tone::Warning,
        _ => Tone::Neutral,
    }
}

fn show_metadata(ui: &mut Ui, p: &Palette, skill: &Skill, last_used: Option<&str>) {
    ui.horizontal_wrapped(|ui| {
        badge(ui, p, status_tone(skill.status), skill.status.label());
        if skill.source.is_some() {
            ui.label(muted(p, origin(skill)));
        }
        if !skill.version.is_empty() {
            ui.label(muted(p, &skill.version));
        }
        if let Some(tokens) = skill.instruction_tokens {
            let label = ui.label(muted(p, format!("~{tokens} instruction tokens")));
            tooltip(label, p, "Estimated from SKILL.md size at about four bytes per token", None);
        }
        if let Some(day) = last_used.and_then(|value| value.get(..10)) {
            let label = ui.label(muted(p, format!("Used {day}")));
            tooltip(label, p, "Based on successful SKILL.md reads in local agent history", None);
        }
    });
}

fn show_skill_details(
    ui: &mut Ui,
    p: &Palette,
    skill: &Skill,
    busy: bool,
    error: &mut Option<String>,
) -> bool {
    if !skill.description.is_empty() {
        ui.label(&skill.description);
    }
    if let Some(source) = &skill.source
        && !source.updated_at.is_empty()
    {
        let recorded = source.updated_at.get(..10).unwrap_or(&source.updated_at);
        ui.label(muted(p, format!("Revision recorded {recorded}")));
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Installed locations").font(ui_font(Weight::SemiBold, 12.0)));
    for location in &skill.locations {
        let scope = if location.project {
            "Workspace"
        } else {
            "User"
        };
        let linked = if location.linked {
            " · via symlink"
        } else {
            ""
        };
        ui.label(muted(
            p,
            format!("{scope} · {}{linked}", home_relative(&location.path)),
        ));
    }
    // A folder of its own already says where the file is.
    if skill.locations.iter().all(|location| location.linked) {
        ui.label(muted(
            p,
            format!("Resolved SKILL.md · {}", home_relative(&skill.file)),
        ));
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if TextButton::new(ButtonKind::Secondary, "Open SKILL.md")
            .icon(Icon::FileText)
            .show(ui, p)
            .clicked()
            && let Err(reason) = open_external_file(&skill.file)
        {
            *error = Some(reason);
        }
        if let Some(url) = skill.source.as_ref().and_then(|source| source.url())
            && TextButton::new(ButtonKind::Ghost, "Open source")
                .icon(Icon::ExternalLink)
                .show(ui, p)
                .clicked()
            && let Err(reason) = open_external_url(url.as_str())
        {
            *error = Some(reason);
        }
        if IconButton::new(Icon::Copy, "Copy SKILL.md path")
            .show(ui, p)
            .clicked()
        {
            ui.ctx()
                .copy_text(skill.file.to_string_lossy().into_owned());
        }
    });
    if skill.update.is_some() {
        let label = if skill.status == Status::Update {
            "Install update"
        } else {
            "Update skill"
        };
        return update_button(ui, p, busy, label);
    }
    false
}

fn show_group_details<'a>(
    ui: &mut Ui,
    p: &Palette,
    group: &[&'a Skill],
    busy: bool,
    error: &mut Option<String>,
) -> Option<&'a Skill> {
    let skill = group[0];
    let mut update = show_skill_details(ui, p, skill, busy, error).then_some(skill);
    let others = &group[1..];
    if !others.is_empty() {
        egui::CollapsingHeader::new("Other installations")
            .id_salt(&skill.directory)
            .icon(fold_icon(p))
            .show(ui, |ui| {
                for &other in others {
                    egui::CollapsingHeader::new(home_relative(&other.directory))
                        .id_salt(&other.directory)
                        .icon(fold_icon(p))
                        .wrap_mode(TextWrapMode::Truncate)
                        .show(ui, |ui| {
                            show_metadata(ui, p, other, None);
                            if show_skill_details(ui, p, other, busy, error) {
                                update = Some(other);
                            }
                        });
                }
            });
    }
    update
}

fn show_skill<'a>(
    ui: &mut Ui,
    p: &Palette,
    group: &[&'a Skill],
    last_used: Option<&str>,
    busy: bool,
    error: &mut Option<String>,
) -> Option<&'a Skill> {
    let skill = group[0];
    let mut update = None;
    egui::Frame::new()
        .fill(if skill.status == Status::Update {
            Tone::Info.fill(p).gamma_multiply(0.06)
        } else {
            Color32::TRANSPARENT
        })
        .inner_margin(egui::Margin::symmetric(16, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 5.0;
            let details = egui::CollapsingHeader::new(
                RichText::new(&skill.name)
                    .font(ui_font(Weight::SemiBold, 15.0))
                    .color(p.foreground),
            )
            .id_salt(&skill.directory)
            .icon(fold_icon(p))
            .wrap_mode(TextWrapMode::Truncate)
            .show(ui, |ui| {
                ui.add_space(4.0);
                update = show_group_details(ui, p, group, busy, error);
                ui.add_space(6.0);
            });
            show_metadata(ui, p, skill, last_used);
            if details.body_returned.is_none()
                && skill.status == Status::Update
                && skill.update.is_some()
                && update_button(ui, p, busy, "Install update")
            {
                update = Some(skill);
            }
        });
    update
}

fn update_button(ui: &mut Ui, p: &Palette, busy: bool, label: &str) -> bool {
    ui.add_enabled_ui(!busy, |ui| {
        TextButton::new(ButtonKind::Secondary, label)
            .icon(Icon::ArrowDown)
            .show(ui, p)
            .clicked()
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_skill_name_stays_inside_the_column() {
        let (ctx, state) = crate::ui::tests::test_ctx_and_state();
        let skill = Skill {
            name: "a-long-skill-name-".repeat(8),
            description: String::new(),
            version: String::new(),
            file: "/skills/long/SKILL.md".into(),
            directory: "/skills/long".into(),
            locations: Vec::new(),
            instruction_tokens: None,
            source: None,
            status: Status::Local,
            update: None,
        };
        let mut taken = egui::Rect::NOTHING;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let column = egui::Rect::from_min_size(ui.max_rect().min, Vec2::new(300.0, 400.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
                show_skill(ui, &state.palette, &[&skill], None, false, &mut None);
                taken = ui.min_rect();
            });
        });
        out.textures_delta.clear();
        assert!(taken.width() <= 300.0, "{taken:?}");
    }
}
