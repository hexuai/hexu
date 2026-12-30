use super::*;
pub(super) fn update(
    c: &Cli,
    p: &Paths,
    tag: &str,
    sum: &str,
    existing: Option<Ui>,
) -> Result<bool> {
    let root = existing
        .as_ref()
        .and_then(|u| u.path.parent())
        .map(Path::to_owned)
        .unwrap_or_else(|| {
            if tempfile::tempfile_in("/Applications").is_ok() {
                "/Applications".into()
            } else {
                home().join("Applications")
            }
        });
    files::mkdir(&root)?;
    files::mkdir(&p.opt)?;
    let app = root.join("TurboPaseo.app");
    let legacy = root.join("TPUI.app");
    if !app.exists()
        && let Some(old) = files::list(&root).into_iter().rev().find(|v| {
            v.file_name().is_some_and(|n| {
                n.to_string_lossy().starts_with(".TurboPaseo.app.")
                    && n.to_string_lossy().ends_with(".old")
            })
        })
    {
        fs::rename(old, &app)?
    }
    if app.exists()
        && !legacy.exists()
        && existing.and_then(|u| u.digest(p)).as_deref() == Some(sum)
    {
        return Ok(false);
    }
    let media = tempfile::tempdir_in(&p.opt)?;
    let disk = media.path().join("disk");
    fs::create_dir(&disk)?;
    let dmg = media.path().join("tpui-macos.dmg");
    asset(c, tag, "tpui-macos.dmg", sum, &dmg)?;
    let stage = tempfile::tempdir_in(&root)?;
    let staged = stage.path().join("TurboPaseo.app");
    if !Command::new("hdiutil")
        .args([
            "attach",
            "-quiet",
            "-nobrowse",
            "-readonly",
            "-noautoopen",
            "-mountpoint",
        ])
        .arg(&disk)
        .arg(dmg)
        .status()?
        .success()
    {
        return Err(error("io", "hdiutil could not mount tpui-macos.dmg"));
    }
    let src = ["TurboPaseo.app", "TPUI.app"]
        .map(|v| disk.join(v))
        .into_iter()
        .find(|p| p.is_dir());
    let copied = src.map(|s| Command::new("ditto").arg(s).arg(&staged).status());
    if !Command::new("hdiutil")
        .args(["detach", "-quiet", "-force"])
        .arg(&disk)
        .status()
        .is_ok_and(|s| s.success())
    {
        let _ = media.keep();
        return Err(error("io", "hdiutil could not detach tpui-macos.dmg"));
    }
    if !copied
        .ok_or_else(|| {
            error(
                "io",
                "tpui-macos.dmg does not contain TurboPaseo.app or TPUI.app",
            )
        })??
        .success()
    {
        return Err(error("io", "ditto could not copy TurboPaseo.app"));
    }
    files::sync_tree(&staged)?;
    if !ui_helper(&staged.join("Contents/MacOS/TPUI"), None, false) {
        return Err(error("io", "downloaded TurboPaseo.app did not start"));
    }
    let old = root.join(format!(".TurboPaseo.app.{}.old", process::id()));
    if app.exists() {
        fs::rename(&app, &old)?
    }
    if let Err(e) = fs::rename(staged, &app) {
        if old.exists() {
            fs::rename(&old, &app)?
        }
        return Err(e.into());
    }
    files::sync_dir(&root);
    for f in [old, legacy] {
        if f.is_dir() {
            fs::remove_dir_all(f)?
        }
    }
    private(
        &p.opt.join("tpui-macos.json"),
        format!("{}\n", json!({"tag":tag,"sha256":sum,"path":app})),
    )?;
    Ok(true)
}
