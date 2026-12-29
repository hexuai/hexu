use super::{
    ButtonKind, Palette, RichText, TextButton, Ui, card, muted, row_rule, section_gap,
    section_heading, setting_row_with,
};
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
            .strftime("Checked %F at %T")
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
        Err(error) => ("Check failed", error.clone(), p.dot_danger),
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
                0 => ("No issues reported", detail, p.dot_success),
                1 => ("1 issue", detail, p.dot_warning),
                n => (
                    "Issues found",
                    format!("{n} issues · {detail}"),
                    p.dot_warning,
                ),
            }
        }
    };
    card(ui, p, |ui| {
        setting_row_with(ui, p, (title, &detail, color), |ui| {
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
    ui.horizontal_wrapped(|ui| {
        ui.label(muted(p, checked.as_str()));
        crate::ui::widgets::copy_button(ui, p, "Copy doctor report as JSON", json);
    });
    section_gap(ui);
    let listener = match report.listener.as_str() {
        "daemon" => "Owned by daemon",
        "no_listener" => "No listener",
        "occupied" => "Port occupied",
        "unverified" => "Ownership unverified",
        "unknown" => "Unknown",
        other => other,
    };
    for (heading, rows) in [
        (
            "Daemon",
            &[
                ("Target endpoint", report.endpoint.as_str()),
                ("Configured endpoint", &report.configured_endpoint),
                ("Listener", listener),
                (
                    "Executable",
                    report.executable.as_deref().unwrap_or("Unknown"),
                ),
            ][..],
        ),
        (
            "Installation",
            &[
                ("Release", report.tag.as_deref().unwrap_or("Unknown")),
                ("Prefix", &report.prefix),
                ("Paseo home", &report.home),
            ][..],
        ),
    ] {
        ui.label(RichText::new(heading).strong());
        ui.add_space(8.0);
        card(ui, p, |ui| {
            for (index, (key, value)) in rows.iter().copied().enumerate() {
                if index > 0 {
                    row_rule(ui, p);
                }
                ui.label(muted(p, key));
                ui.label(value);
            }
        });
        section_gap(ui);
    }
}
