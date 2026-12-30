use super::{ButtonKind, Icon, Palette, SettingsSection, TextButton, Tone, Ui, muted, notice};
use crate::skills::bundled::Check;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Default)]
struct Job {
    previous: Arc<Check>,
    result: Arc<OnceLock<Arc<Check>>>,
    updating: bool,
}

fn id() -> egui::Id {
    egui::Id::unique("settings/bundled-skills")
}

impl Job {
    fn get(ui: &Ui) -> Self {
        ui.data(|data| data.get_temp::<Self>(id()))
            .unwrap_or_else(|| Self::start(ui, Arc::default(), false))
    }

    fn start(ui: &Ui, previous: Arc<Check>, updating: bool) -> Self {
        let job = Self {
            previous: previous.clone(),
            updating,
            ..Self::default()
        };
        let result = job.result.clone();
        let ctx = ui.ctx().clone();
        if let Err(error) = std::thread::Builder::new()
            .name("bundled-skills".into())
            .spawn(move || {
                let check = if updating {
                    previous.update()
                } else {
                    previous.recheck()
                };
                let _ = result.set(Arc::new(check));
                crate::pane::wake_panes(&ctx, &[crate::pane::Pane::Conversation]);
            })
        {
            let mut check = Check::default();
            check
                .errors
                .push(format!("Could not check skills: {error}"));
            let _ = job.result.set(Arc::new(check));
        }
        ui.data_mut(|data| data.insert_temp(id(), job.clone()));
        job
    }

    fn check(&self) -> &Arc<Check> {
        self.result.get().unwrap_or(&self.previous)
    }
}

pub(super) fn warning(ui: &Ui) -> bool {
    let job = Job::get(ui);
    job.check().warning.is_some() || !job.check().errors.is_empty()
}

pub(super) fn refresh(ui: &Ui) {
    if let Some(check) = Job::get(ui).result.get() {
        Job::start(ui, check.clone(), false);
    }
}

pub(super) fn banner(ui: &mut Ui, p: &Palette, doctor: Option<&mut SettingsSection>) {
    let job = Job::get(ui);
    let check = job.check();
    let busy = job.result.get().is_none();
    if let Some(message) = &check.warning {
        notice(ui, p, Icon::TriangleAlert, Tone::Warning, message);
        ui.add_space(8.0);
    }
    for error in &check.errors {
        notice(ui, p, Icon::TriangleAlert, Tone::Danger, error);
        ui.add_space(8.0);
    }
    if let Some(active) = doctor {
        if check.warning.is_some() || !check.errors.is_empty() {
            if TextButton::new(ButtonKind::Secondary, "Open Skills")
                .show(ui, p)
                .clicked()
            {
                *active = SettingsSection::Skills;
                ui.ctx().request_repaint();
            }
            ui.add_space(12.0);
        }
        return;
    }
    if busy {
        ui.label(muted(
            p,
            if job.updating {
                "Updating outdated skills…"
            } else {
                "Checking local skills…"
            },
        ));
    } else {
        if check.updated > 0 {
            ui.label(muted(p, "Skills updated. Reload your agent’s skills."));
        }
        if check.can_update() {
            ui.label(muted(
                p,
                "Replaces bundled files, including local edits. Keeps a backup beside each skill.",
            ));
            ui.add_space(8.0);
        }
        ui.horizontal_wrapped(|ui| {
            if check.can_update()
                && TextButton::new(ButtonKind::Primary, "Update outdated skills")
                    .show(ui, p)
                    .clicked()
            {
                Job::start(ui, check.clone(), true);
            }
            if TextButton::new(ButtonKind::Secondary, "Recheck skills")
                .icon(Icon::RefreshCw)
                .show(ui, p)
                .clicked()
            {
                refresh(ui);
            }
        });
    }
    ui.add_space(12.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::settings::{self, SettingsAction, doctor};
    use egui::{Event, Pos2};
    use std::fs;

    #[test]
    fn busy_and_failed_skill_updates_show_feedback() {
        let (ctx, _state) = crate::ui::tests::test_ctx_and_state();
        let p = Palette::for_theme(crate::theme::ThemeKind::PaseoDark);
        let job = Job {
            updating: true,
            ..Job::default()
        };
        ctx.data_mut(|data| data.insert_temp(id(), job.clone()));
        let render = || {
            let out = ctx.run_ui(egui::RawInput::default(), |ui| banner(ui, &p, None));
            let mut text = String::new();
            for shape in &out.shapes {
                if let egui::Shape::Text(label) = &shape.shape {
                    text.push_str(label.galley.text());
                }
            }
            out.drop_without_applying_deltas();
            text
        };
        assert!(render().contains("Updating outdated skills"));
        let mut failed = Check::default();
        failed.errors.push("Could not update paseo".into());
        assert!(job.result.set(Arc::new(failed)).is_ok());
        let text = render();
        assert!(
            text.contains("Could not update paseo") && text.contains("Recheck skills"),
            "{text}"
        );
    }

    #[test]
    fn doctor_and_skills_share_warnings_and_one_click_clears_both() {
        let home = std::env::temp_dir().join(format!("tpui-doctor-skills-{}", std::process::id()));
        let bundle = home.join("bundle");
        for name in ["paseo", "turbopaseo"] {
            for (root, text) in [(&bundle, "current"), (&home.join(".cursor/skills"), "old")] {
                let dir = root.join(name);
                fs::create_dir_all(&dir).unwrap();
                fs::write(dir.join("SKILL.md"), text).unwrap();
            }
        }
        let (ctx, _state) = crate::ui::tests::test_ctx_and_state();
        let p = Palette::for_theme(crate::theme::ThemeKind::PaseoDark);
        let job = Job::default();
        assert!(
            job.result
                .set(Arc::new(Check::scan(&home, &bundle)))
                .is_ok()
        );
        ctx.data_mut(|data| data.insert_temp(id(), job));
        doctor::healthy(&ctx);
        let render = |section: &mut SettingsSection, events: Vec<Event>| {
            let mut badge = false;
            let out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    badge = doctor::warning(ui);
                    match section {
                        SettingsSection::Doctor => doctor::show(ui, &p, section),
                        SettingsSection::Skills => settings::show_skills_section(
                            ui,
                            &p,
                            settings::ConnectionTone::Offline,
                            None,
                            &mut SettingsAction::default(),
                        ),
                        _ => unreachable!(),
                    }
                },
            );
            let mut text = String::new();
            let mut button = None;
            for shape in &out.shapes {
                if let egui::Shape::Text(label) = &shape.shape {
                    text.push_str(label.galley.text());
                    if matches!(
                        label.galley.text(),
                        "Open Skills" | "Update outdated skills"
                    ) {
                        button = Some(label.visual_bounding_rect().center());
                    }
                }
            }
            out.drop_without_applying_deltas();
            (text, button, badge)
        };
        let click = |section: &mut SettingsSection, pos: Pos2| {
            for pressed in [true, false] {
                render(
                    section,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
        };
        let mut section = SettingsSection::Doctor;
        for expected in ["Open Skills", "Update outdated skills"] {
            let (text, button, badge) = render(&mut section, vec![]);
            assert!(
                badge && text.contains("Outdated local skills") && text.contains(expected),
                "{text}"
            );
            assert!(
                text.contains("paseo") && text.contains("turbopaseo") && text.contains(".cursor")
            );
            click(&mut section, button.unwrap());
        }
        let job = ctx.data(|data| data.get_temp::<Job>(id())).unwrap();
        assert!(job.updating);
        let result = job.result.wait();
        assert!(result.errors.is_empty(), "{:?}", result.errors);
        assert_eq!(result.updated, 2);
        for mut section in [SettingsSection::Skills, SettingsSection::Doctor] {
            let (text, button, badge) = render(&mut section, vec![]);
            assert!(
                !badge && button.is_none() && !text.contains("Outdated local skills"),
                "{text}"
            );
        }
        fs::remove_dir_all(home).unwrap();
    }
}
