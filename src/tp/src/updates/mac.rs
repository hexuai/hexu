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
    if let Some(ui) = installed_ui(p).filter(|u| u.path.is_dir()) {
        keep_ui(p, &ui, tag)?
    }
    place(p, stage, &app, tag, sum)?;
    versions::prune(p, versions::UI, tag);
    Ok(true)
}
/// Puts the app in `stage`, a folder next to `app`, in place of `app`.
fn place(p: &Paths, stage: tempfile::TempDir, app: &Path, tag: &str, sum: &str) -> Result {
    let root = app.parent().unwrap();
    let staged = stage.path().join("TurboPaseo.app");
    if app.exists() {
        use std::os::unix::ffi::OsStrExt;
        let from =
            std::ffi::CString::new(staged.as_os_str().as_bytes()).map_err(io::Error::other)?;
        let to = std::ffi::CString::new(app.as_os_str().as_bytes()).map_err(io::Error::other)?;
        if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_SWAP) } != 0 {
            return Err(io::Error::last_os_error().into());
        }
    } else {
        fs::rename(&staged, app)?;
    }
    if let Err(error) = fs::File::open(root)
        .and_then(|dir| dir.sync_all())
        .and_then(|()| fs::File::open(stage.path())?.sync_all())
    {
        let preserved = stage.keep();
        return Err(super::error(
            "io",
            format!(
                "could not sync installed app: {error}; staging kept at {}",
                preserved.display()
            ),
        ));
    }
    for f in [staged, root.join("TPUI.app")] {
        if f.is_dir() {
            fs::remove_dir_all(f)?
        }
    }
    private(
        &p.opt.join("tpui-macos.json"),
        format!("{}\n", json!({"tag":tag,"sha256":sum,"path":app})),
    )
}
/// Puts a copy of the kept app `from` in place of `app`.
pub(super) fn restore(p: &Paths, from: &Path, app: &Path, tag: &str) -> Result {
    let root = app.parent().unwrap();
    let stage = tempfile::tempdir_in(root)?;
    let staged = stage.path().join("TurboPaseo.app");
    if !Command::new("ditto")
        .arg(from)
        .arg(&staged)
        .status()?
        .success()
    {
        return Err(error("io", "ditto could not copy TurboPaseo.app"));
    }
    // The sum is that of a disk image, which this app no longer has.
    place(p, stage, &root.join("TurboPaseo.app"), tag, "")
}

pub(super) fn recover(p: &Paths) -> Result {
    let recorded = read(p.opt.join("tpui-macos.json"))
        .and_then(|s| serde_json::from_str::<Json>(&s).ok())
        .unwrap_or_default();
    let mut roots = vec![PathBuf::from("/Applications"), home().join("Applications")];
    let path = Path::new(recorded.s("path"));
    if let Some(root) = path.parent().filter(|root| root.is_absolute()) {
        roots.insert(0, root.to_owned());
    }
    for root in &roots {
        let app = root.join("TurboPaseo.app");
        if !app.exists()
            && let Some(old) = files::list(&root).into_iter().rev().find(|v| {
                v.file_name().is_some_and(|n| {
                    n.to_string_lossy().starts_with(".TurboPaseo.app.")
                        && n.to_string_lossy().ends_with(".old")
                })
            })
        {
            fs::rename(old, &app)?;
            files::sync_dir(root);
        }
    }
    Ok(())
}
