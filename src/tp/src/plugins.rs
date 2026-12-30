use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
const MARK: &str = ".turbopaseo-bundled";
const STATE: &str = ".turbopaseo-seeded.json";
fn dir(p: &Path) -> bool {
    p.symlink_metadata().is_ok_and(|m| m.is_dir())
}
fn json_file(p: impl AsRef<Path>) -> Json {
    read(p)
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default()
}
pub fn managed(home: &Path) -> bool {
    let plugins = home.join("plugins");
    [home, &plugins].iter().any(|p| {
        [STATE, ".turbopaseo-bundled-plugins.json"]
            .iter()
            .any(|file| p.join(file).exists())
    }) || files::list(&plugins).iter().any(|p| {
        dir(p)
            && !p.file_name().unwrap().to_string_lossy().starts_with('.')
            && p.join(MARK).exists()
    })
}
pub fn preserve(home: &Path) -> bool {
    home.exists()
        && !managed(home)
        && [
            "config.json",
            "paseo.db",
            "daemon.sqlite",
            "daemon.pid",
            "paseo.pid",
            "daemon.sock",
            "paseo.sock",
        ]
        .iter()
        .any(|f| home.join(f).symlink_metadata().is_ok())
}
fn valid(id: &str) -> bool {
    id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
pub fn bundled(release: &Path) -> Vec<(String, PathBuf)> {
    let root = release.join("plugins");
    let mut found = vec![];
    if !dir(&root) {
        return found;
    }
    let mut seen = BTreeSet::new();
    for src in files::list(root) {
        let manifest = src.join("paseo-plugin.json");
        if !dir(&src)
            || src.file_name().unwrap().to_string_lossy().starts_with('.')
            || !manifest.symlink_metadata().is_ok_and(|m| m.is_file())
        {
            continue;
        }
        let id = json_file(manifest).s("id").to_owned();
        if valid(&id) && seen.insert(id.clone()) {
            found.push((id, src))
        }
    }
    found
}
fn tree(src: &Path, dest: Option<&Path>, prefix: &str, hash: &mut Sha256) -> Result {
    let mut paths = fs::read_dir(src)?.collect::<io::Result<Vec<_>>>()?;
    paths.sort_by_key(|e| e.file_name());
    for e in paths {
        let n = e.file_name();
        let name = n.to_string_lossy();
        if name == ".git" || name == MARK {
            continue;
        }
        let p = e.path();
        let target = dest.map(|d| d.join(&n));
        let kind = e.file_type()?;
        let rel = format!("{prefix}{name}");
        if kind.is_dir() {
            hash.update(format!("D:{rel}\n"));
            if let Some(t) = &target {
                fs::create_dir(t)?
            }
            tree(&p, target.as_deref(), &format!("{rel}/"), hash)?;
        } else if kind.is_file() {
            hash.update(format!("F:{rel}\n"));
            hash.update(fs::read(&p)?);
            hash.update(b"\n");
            if let Some(t) = target {
                fs::copy(&p, t)?;
            }
        }
    }
    Ok(())
}
fn recover(root: &Path, id: &str) -> Result {
    let target = root.join(id);
    for p in files::list(root).into_iter().rev() {
        let name = p.file_name().unwrap().to_string_lossy();
        if !dir(&p) {
            continue;
        }
        let old = name.starts_with(&format!(".{id}.old."));
        if old && target.symlink_metadata().is_err() {
            fs::rename(p, &target)?;
            files::sync_dir(root)
        } else if old || name.starts_with(&format!(".{id}.stage.")) {
            fs::remove_dir_all(p)?
        }
    }
    Ok(())
}
fn swap(root: &Path, id: &str, src: &Path, marker: &Json) -> Result {
    let target = root.join(id);
    let old = root.join(format!(".{id}.old.{}", process::id()));
    let stage = tempfile::Builder::new()
        .prefix(&format!(".{id}.stage."))
        .tempdir_in(root)?;
    tree(src, Some(stage.path()), "", &mut Sha256::new())?;
    files::save(&stage.path().join(MARK), marker)?;
    files::sync_tree(stage.path())?;
    if target.exists() {
        fs::rename(&target, &old)?
    }
    if let Err(e) = fs::rename(stage.path(), &target) {
        if old.exists() && !target.exists() {
            fs::rename(&old, &target)?
        }
        return Err(e.into());
    }
    files::sync_dir(root);
    if old.exists() {
        fs::remove_dir_all(old)?
    }
    Ok(())
}
fn eligible(path: &Path) -> bool {
    let auth = json_file(path.join("auth.json"));
    let tokens = &auth["tokens"];
    let account = tokens.s("account_id");
    if auth["auth_mode"] != "chatgpt"
        || !auth.s("OPENAI_API_KEY").is_empty()
        || account.trim().is_empty()
    {
        return false;
    }
    let parts = tokens.s("access_token").split('.').collect::<Vec<_>>();
    if parts.len() != 3
        || parts.iter().any(|s| {
            s.is_empty()
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
    {
        return false;
    }
    let decode = |s: &str| {
        URL_SAFE_NO_PAD
            .decode(s)
            .ok()
            .and_then(|b| serde_json::from_slice::<Json>(&b).ok())
            .unwrap_or_default()
    };
    let claims = decode(parts[1]);
    let now = chrono::Utc::now().timestamp_millis() as f64 / 1000.;
    let info = &claims["https://api.openai.com/auth"];
    let methods = if info["amr"].is_null() {
        claims.arr("amr")
    } else {
        info.arr("amr")
    };
    decode(parts[0])["alg"] == "RS256"
        && claims["iss"] == "https://auth.openai.com"
        && claims["exp"].as_f64().is_some_and(|n| n > now)
        && claims
            .get("nbf")
            .is_none_or(|v| v.as_f64().is_some_and(|n| n <= now))
        && !claims.s("session_id").trim().is_empty()
        && info["chatgpt_account_id"] == account
        && methods.iter().all(Json::is_string)
        && methods.iter().any(|m| m == "hwk")
        && json_file(path.join("models_cache.json"))
            .arr("models")
            .iter()
            .any(|m| {
                let a = &m["available_access_programs"];
                !m.s("slug").is_empty()
                    && a["daybreak_availability"] == "available"
                    && a.arr("cyber")
                        .iter()
                        .any(|v| v == "daybreak_blue" || v == "daybreak_red")
            })
}
fn enabled(id: &str, base: &Path) -> bool {
    match id {
        "paseo-daybreak" => {
            let codex = var("CODEX_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home().join(".codex"));
            var("CODEX_API_KEY").is_none()
                && var("OPENAI_API_KEY").is_none()
                && codex.is_absolute()
                && eligible(&codex)
                || files::list(base.join("paseo-subscriptions/data/homes"))
                    .iter()
                    .any(|p| dir(p) && eligible(p))
        }
        "sortie" => env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .chain([
                home().join(".local/bin"),
                "/usr/local/bin".into(),
                "/opt/homebrew/bin".into(),
            ])
            .filter(|d| d.is_absolute())
            .any(|d| {
                #[cfg(windows)]
                {
                    ["exe", "cmd", "bat"]
                        .iter()
                        .any(|s| d.join(format!("sortie.{s}")).is_file())
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    d.join("sortie")
                        .metadata()
                        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                }
            }),
        _ => true,
    }
}
pub fn sync(p: &Paths, tag: &str) -> Result<Json> {
    let release = p.current().unwrap_or_default();
    let mut data = json!({
        "home": p.home,
        "release": release,
        "tag": p.tag(),
        "seeded": [],
        "updated": [],
        "unchanged": [],
        "skipped_user": [],
        "skipped_removed": [],
        "changed": false,
    });
    let sources = bundled(&p.opt.join(&release));
    if sources.is_empty() {
        return Ok(data);
    }
    let root = p.home.join("plugins");
    files::mkdir(&root)?;
    let config = p.home.join("config.json");
    let _lock = Lock::acquire(&p.home.join(".turbopaseo-config.lock"), &config)?;
    let state = root.join(STATE);
    let managed = json_file(root.join("sources.json"));
    let mut ids = json_file(&state)
        .arr("seeded")
        .iter()
        .filter_map(Json::as_str)
        .filter(|id| valid(id))
        .map(String::from)
        .collect::<BTreeSet<_>>();
    let initial = ids.clone();
    let snapshot = config_snapshot(&config)?;
    let exists = snapshot.is_some();
    let cfg = parse_config(snapshot.as_deref());
    let bad = !cfg.is_object();
    if bad {
        warn(format!(
            "left {} unchanged (invalid JSON)",
            config.display()
        ))
    }
    let mut entries = Vec::new();
    for (id, src) in sources {
        recover(&root, &id)?;
        let target = root.join(&id);
        let marker = target.join(MARK);
        let present = target.symlink_metadata().is_ok();
        let entry = &cfg["plugins"][&id];
        let points = entry["path"]
            .as_str()
            .is_some_and(|s| !s.is_empty() && resolve(s) == target);
        let category = if managed.get(&id).is_some()
            || present && (!dir(&target) || !marker.is_file())
            || entry.is_object() && !points
        {
            "skipped_user"
        } else if ids.contains(&id) && (!present || exists && !bad && !entry.is_object()) {
            "skipped_removed"
        } else {
            let mut hash = Sha256::new();
            tree(&src, None, "", &mut hash)?;
            let digest = format!("{:x}", hash.finalize());
            let old = json_file(&marker);
            let same = present && old["tag"] == tag && old["digest"] == digest;
            if !same {
                swap(
                    &root,
                    &id,
                    &src,
                    &json!({"version":1,"id":id,"tag":tag,"digest":digest}),
                )?
            }
            if !points && !bad {
                entries.push((
                    id.clone(),
                    json!({"source":"directory","path":target,"enabled":enabled(&id,&p.home)}),
                ));
            }
            ids.insert(id.clone());
            if !present {
                "seeded"
            } else if same && (bad || points) {
                "unchanged"
            } else {
                "updated"
            }
        };
        data[category].as_array_mut().unwrap().push(json!(id));
    }
    if !entries.is_empty() {
        merge_plugin_config(
            &config,
            &entries,
            cfg.get("pluginsEnabled").is_none(),
            || {},
        )?;
    }
    if ids != initial || !state.exists() && !bad && !data.arr("skipped_user").is_empty() {
        files::save(&state, &json!({"version":1,"seeded":ids}))?
    }
    data["changed"] = json!(!data.arr("seeded").is_empty() || !data.arr("updated").is_empty());
    Ok(data)
}
fn config_snapshot(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn parse_config(bytes: Option<&[u8]>) -> Json {
    match bytes {
        Some(bytes) => serde_json::from_slice(bytes).unwrap_or_default(),
        None => json!({
            "version": 1,
            "daemon": {"listen":"127.0.0.1:6767","cors":{"allowedOrigins":["https://app.paseo.sh"]},"relay":{"enabled":false}},
            "app": {"baseUrl":"https://app.paseo.sh"},
        }),
    }
}

fn merge_plugin_config(
    path: &Path,
    entries: &[(String, Json)],
    seed_plugins_enabled: bool,
    mut before_compare: impl FnMut(),
) -> Result {
    for _ in 0..5 {
        let snapshot = config_snapshot(path)?;
        let mut cfg = parse_config(snapshot.as_deref());
        if !cfg.is_object()
            || cfg
                .get("plugins")
                .is_some_and(|value| !value.is_object() && !value.is_null())
        {
            return Err(error(
                "conflict",
                format!(
                    "{} no longer contains a valid plugin configuration",
                    path.display()
                ),
            ));
        }
        for (id, entry) in entries {
            if cfg["plugins"].get(id).is_none() {
                cfg["plugins"][id] = entry.clone();
            }
        }
        if seed_plugins_enabled && cfg.get("pluginsEnabled").is_none() {
            cfg["pluginsEnabled"] = json!(true);
        }
        let body = format!("{cfg:#}\n");
        // The daemon does not take this lock, so check again after staging and syncing the file.
        if files::atomic_if(
            path,
            0o600,
            |file| file.write_all(body.as_bytes()),
            || {
                before_compare();
                Ok(config_snapshot(path)? == snapshot)
            },
        )? {
            return Ok(());
        }
    }
    Err(error(
        "conflict",
        format!("{} changed repeatedly during plugin sync", path.display()),
    ))
}

pub fn auto(c: &Cli, p: &Paths, tag: &str) -> Result<bool> {
    if preserve(&p.home) {
        c.note(format!(
            "existing Paseo installation detected in {}; left config.json and plugins untouched",
            p.home.display()
        ));
        c.note("run \"tp migrate\" when ready to migrate to the TurboPaseo daemon, or \"tp plugins sync\" to seed bundled plugins explicitly");
        return Ok(false);
    }
    let j = sync(p, tag)?;
    let mut notes = vec![];
    for k in ["seeded", "updated"] {
        let n = j.arr(k).len();
        if n > 0 {
            notes.push(format!(
                "{k} {n} bundled plugin{}",
                if n == 1 { "" } else { "s" }
            ))
        }
    }
    if !notes.is_empty() {
        c.note(format!(
            "{} in {}",
            notes.join(", "),
            p.home.join("plugins").display()
        ))
    }
    Ok(j.yes("changed"))
}
pub fn command(c: &Cli, p: &Paths) -> Result {
    let _lock = p.lock()?;
    p.required()?;
    let data = sync(p, &p.tag().or_else(|| p.current()).unwrap_or_default())?;
    let mut lines = vec![];
    for (k, label) in [
        ("seeded", "seeded"),
        ("updated", "updated"),
        ("unchanged", "up to date"),
        ("skipped_user", "preserved user-installed"),
        ("skipped_removed", "skipped removed"),
    ] {
        if !data.arr(k).is_empty() {
            lines.push(format!(
                "{label}: {}",
                data.arr(k)
                    .iter()
                    .filter_map(Json::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        }
    }
    if lines.is_empty() {
        lines.push("no bundled plugins in the active release".into())
    }
    if data.yes("changed") {
        c.note("switch a running daemon to the synced plugins with tp restart")
    }
    c.emit(data, lines.join("\n"))
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    #[test]
    fn daemon_config_change_during_plugin_sync_is_preserved() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.json");
        files::save(&path, &json!({"daemon":{"password":"original"}})).unwrap();
        let mut hook_ran = false;
        merge_plugin_config(
            &path,
            &[("sortie".into(), json!({"enabled":true}))],
            true,
            || {
                if !hook_ran {
                    files::save(
                        &path,
                        &json!({
                            "daemon":{"password":"changed"},
                            "pluginsEnabled":false,
                            "plugins":{"other":{"enabled":true}}
                        }),
                    )
                    .unwrap();
                    hook_ran = true;
                }
            },
        )
        .unwrap();
        let saved = json_file(path);
        assert_eq!(saved["daemon"]["password"], "changed");
        assert_eq!(saved["pluginsEnabled"], false);
        assert_eq!(saved["plugins"]["other"]["enabled"], true);
        assert_eq!(saved["plugins"]["sortie"]["enabled"], true);
    }
}
