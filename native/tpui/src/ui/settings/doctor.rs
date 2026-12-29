use super::{
    ButtonKind, Palette, RichText, TextButton, Ui, card, muted, row_rule, section_gap,
    section_heading, status_row,
};
use crate::state::plural;
use crate::theme::{ui_font, ui_row};
use crate::ui::widgets::paint_cached_text;
use egui::{Align, Align2, Layout, Sense, UiBuilder, Vec2};
use fastframe_fonts::Weight;
use serde::Deserialize;
use std::process::Command;
use std::sync::{Arc, OnceLock};

#[derive(Deserialize)]
struct Report {
    prefix: String,
    tag: Option<String>,
    home: String,
    endpoint: String,
    configured_endpoint: String,
    daemon: Option<Daemon>,
    executable: Option<String>,
    listener: String,
    issues: Vec<String>,
}

#[derive(Deserialize)]
struct Daemon {
    pid: Option<u32>,
    listen: Option<String>,
}

struct Snapshot {
    report: Report,
    checked: String,
    json: String,
}

type Check = Arc<OnceLock<Result<Snapshot, String>>>;

fn run() -> Result<Snapshot, String> {
    let name = if cfg!(windows) { "tp.exe" } else { "tp" };
    let local = std::env::var_os("TP_PREFIX")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".local")))
        .map(|prefix| prefix.join("bin").join(name));
    let output = Command::new(
        local
            .filter(|path| path.is_file())
            .unwrap_or_else(|| name.into()),
    )
    .args(["doctor", "--json"])
    .output()
    .map_err(|error| format!("Could not start tp doctor. Check that tp is installed. {error}"))?;
    if !output.status.success() {
        let message = if output.stderr.is_empty() {
            &output.stdout
        } else {
            &output.stderr
        };
        return Err(format!(
            "tp doctor failed ({}). {}",
            output.status,
            String::from_utf8_lossy(message).trim()
        ));
    }
    let report = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Could not read the tp doctor report. {error}"))?;
    Ok(Snapshot {
        report,
        checked: jiff::Timestamp::now()
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .strftime("Checked %b %-d, %H:%M")
            .to_string(),
        json: String::from_utf8_lossy(&output.stdout).into_owned(),
    })
}

fn start(ctx: egui::Context) -> Check {
    let check = Check::default();
    let result = check.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("tp-doctor".into())
        .spawn(move || {
            let _ = result.set(run());
            ctx.request_repaint();
        })
    {
        let _ = check.set(Err(error.to_string()));
    }
    check
}

pub(super) fn show(ui: &mut Ui, p: &Palette) {
    section_heading(
        ui,
        p,
        "Doctor",
        "Check the local installation and daemon with tp doctor.",
    );
    let id = egui::Id::unique("settings/doctor");
    let check = ui
        .data(|data| data.get_temp::<Check>(id))
        .unwrap_or_else(|| {
            let check = start(ui.ctx().clone());
            ui.data_mut(|data| data.insert_temp(id, check.clone()));
            check
        });
    let Some(result) = check.get() else {
        ui.label(muted(p, "Checking local installation…"));
        return;
    };
    let (title, detail, color) = match result {
        Err(error) => ("Check failed".to_owned(), error.clone(), p.dot_danger),
        Ok(Snapshot { report, .. }) => {
            let detail = match &report.daemon {
                Some(Daemon {
                    pid: Some(pid),
                    listen,
                }) => format!("PID {pid} · {}", listen.as_deref().unwrap_or("Not ready")),
                Some(_) => "Daemon stopped".into(),
                None => "Daemon status unavailable".into(),
            };
            match report.issues.len() {
                0 => ("No issues found".to_owned(), detail, p.dot_success),
                n => (format!("{} found", plural(n, "issue")), detail, p.dot_warning),
            }
        }
    };
    card(ui, p, |ui| {
        status_row(ui, p, (&title, &detail, color), |ui| {
            if TextButton::new(ButtonKind::Secondary, "Run again")
                .show(ui, p)
                .clicked()
            {
                let next = start(ui.ctx().clone());
                ui.data_mut(|data| data.insert_temp(id, next));
                ui.ctx().request_repaint();
            }
        });
        if let Ok(Snapshot { report, .. }) = result {
            for issue in &report.issues {
                row_rule(ui, p);
                ui.label(RichText::new(issue).color(p.foreground));
            }
        }
    });
    let Ok(Snapshot {
        report,
        checked,
        json,
    }) = result
    else {
        return;
    };
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(muted(p, checked.as_str()));
        crate::ui::widgets::copy_button(ui, p, "Copy the report as JSON", json);
    });
    let listener = match report.listener.as_str() {
        "daemon" => "Owned by the daemon",
        "no_listener" => "No listener",
        "occupied" => "Port occupied",
        "unverified" => "Ownership unverified",
        "unknown" => "Unknown",
        other => other,
    };
    let executable = report.executable.as_deref().unwrap_or("Unknown");
    let release = report.tag.as_deref().unwrap_or("Unknown");
    section_gap(ui);
    section_heading(ui, p, "Daemon", "Where the local daemon is expected and what answers there.");
    card(ui, p, |ui| {
        fact(ui, p, "Target endpoint", &report.endpoint);
        fact(ui, p, "Configured endpoint", &report.configured_endpoint);
        fact(ui, p, "Listener", listener);
        fact(ui, p, "Executable", executable);
    });
    section_gap(ui);
    section_heading(ui, p, "Installation", "The release and the folders it uses.");
    card(ui, p, |ui| {
        fact(ui, p, "Release", release);
        fact(ui, p, "Prefix", &report.prefix);
        fact(ui, p, "Paseo home", &report.home);
    });
}

/// A name with its value, which shows whole on hover where it is cut.
fn fact(ui: &mut Ui, p: &Palette, name: &str, value: &str) {
    let size = Vec2::new(ui.available_width(), ui_row(24.0));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let font = ui_font(Weight::Regular, 13.0);
    paint_cached_text(ui.painter(), rect.left_center(), Align2::LEFT_CENTER, name, font.clone(), p.foreground_muted);
    let area = rect.with_min_x(rect.left() + ui_row(160.0));
    let columns = Layout::left_to_right(Align::Center);
    let mut cell = ui.new_child(UiBuilder::new().max_rect(area).layout(columns));
    cell.add(egui::Label::new(RichText::new(value).font(font).color(p.foreground)).truncate());
}
