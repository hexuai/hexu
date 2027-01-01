use super::fs_ops::{self, EXE, InstallerError, Result};
use super::trust;
use serde_json::Value as Json;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

pub const CLI_REPO: &str = "hexuai/hexu-cli";
pub const UI_REPO: &str = "hexuai/hexu-ui";
pub const SERVER_REPO: &str = "hexuai/hexu-server";

pub fn host() -> String {
    format!(
        "{}-{}",
        if cfg!(target_os = "macos") {
            "darwin"
        } else {
            env::consts::OS
        },
        match env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            other => other,
        }
    )
}

pub fn hexu_asset() -> String {
    format!("hexu-{}{EXE}", host())
}

pub fn ui_asset() -> Option<(&'static str, &'static str)> {
    match host().as_str() {
        "windows-x64" => Some(("hexu-ui-windows-x64.exe", "hexu-ui.exe")),
        "linux-x64" => Some(("hexu-ui-linux-x64", "hexu-ui")),
        "darwin-arm64" | "darwin-x64" => Some(("hexu-ui-macos.dmg", "hexu.app")),
        _ => None,
    }
}

pub fn daemon_asset_candidates() -> [String; 2] {
    let h = host();
    [
        format!("hexu-server-{h}{EXE}"),
        format!("hexud-{h}{EXE}"),
    ]
}

pub fn github_base() -> String {
    fs_ops::env_non_empty("HEXU_GITHUB")
        .unwrap_or_else(|| "https://github.com".into())
        .trim_end_matches('/')
        .to_owned()
}

pub fn api_base() -> String {
    if let Some(override_base) = fs_ops::env_non_empty("HEXU_INSTALLER_API_BASE") {
        return override_base.trim_end_matches('/').to_owned();
    }
    let base = github_base();
    if base == "https://github.com" {
        "https://api.github.com".into()
    } else {
        base
    }
}

pub fn release_url(repo: &str, tag: &str, asset: &str) -> String {
    format!("{}/{repo}/releases/download/{tag}/{asset}", github_base())
}

pub fn safe_tag(s: &str) -> bool {
    !matches!(s, "" | "." | "..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

pub fn is_hexu_tag(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("hexu-v") else {
        return false;
    };
    let (ver, suffix) = rest.split_once('-').map_or((rest, None), |(a, b)| (a, Some(b)));
    let mut parts = ver.split('.');
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    let ok_ver = parts.next().is_some_and(digits)
        && parts.next().is_some_and(digits)
        && parts.next().is_some_and(digits)
        && parts.next().is_none();
    ok_ver
        && suffix.is_none_or(|n| {
            !n.is_empty() && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit())
        })
}

pub fn is_server_tag(s: &str) -> bool {
    s.starts_with("hexu-server-v") || s.starts_with('v')
}

pub fn is_ui_tag(s: &str) -> bool {
    s.starts_with("hexu-ui-v") || s.starts_with('v')
}

pub fn tag_rank(s: &str) -> (bool, Vec<u64>) {
    (
        is_hexu_tag(s) || s.starts_with("hexu-ui-v") || s.starts_with("hexu-server-v"),
        s.split(|c: char| !c.is_ascii_digit())
            .filter_map(|n| n.parse().ok())
            .collect(),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseTarget {
    pub repo: String,
    pub tag: String,
    pub asset: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredReleases {
    pub hexu: Option<ReleaseTarget>,
    pub ui: Option<ReleaseTarget>,
    pub daemon: Option<ReleaseTarget>,
}

#[derive(Clone, Copy, Debug)]
pub struct DownloadProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub bytes_per_sec: f64,
}

fn select_from_list<'a>(list: &'a [Json], asset: &str, track: &str) -> Option<&'a str> {
    list.iter()
        .filter(|j| {
            j["draft"] != true
                && j["prerelease"] != true
                && j["assets"]
                    .as_array()
                    .is_some_and(|arr| arr.iter().any(|a| a["name"] == asset))
        })
        .filter_map(|j| j["tag_name"].as_str())
        .filter(|tag| {
            safe_tag(tag)
                && match track {
                    "hexu" => is_hexu_tag(tag),
                    "ui" => is_ui_tag(tag),
                    _ => is_server_tag(tag),
                }
        })
        .max_by_key(|tag| tag_rank(tag))
}

fn select_daemon_from_list(list: &[Json], candidates: &[String]) -> Option<ReleaseTarget> {
    list.iter()
        .filter(|j| j["draft"] != true && j["prerelease"] != true)
        .filter_map(|j| {
            let tag = j["tag_name"].as_str()?;
            if !safe_tag(tag) || !is_server_tag(tag) {
                return None;
            }
            let assets = j["assets"].as_array()?;
            let asset = candidates
                .iter()
                .find(|cand| assets.iter().any(|a| a["name"] == cand.as_str()))?;
            Some(ReleaseTarget {
                repo: SERVER_REPO.to_owned(),
                tag: tag.to_owned(),
                asset: asset.clone(),
            })
        })
        .max_by(|a, b| tag_rank(&a.tag).cmp(&tag_rank(&b.tag)))
}

/// How often a request or download is tried when the connection fails.
const ATTEMPTS: u32 = 3;

/// Whether the connection failed on a certificate that nothing here trusts.
fn untrusted(err: &ureq::Error) -> bool {
    err.to_string().contains("certificate")
}

/// Whether asking again can help. A refused or unknown address stays that way.
fn transient(err: &ureq::Error) -> bool {
    match err {
        err if untrusted(err) => false,
        ureq::Error::Timeout(_) => true,
        ureq::Error::Io(err) => err.kind() != io::ErrorKind::ConnectionRefused,
        _ => false,
    }
}

#[derive(Clone, Copy)]
pub struct Net {
    pub timeout_secs: u64,
}

impl Default for Net {
    fn default() -> Self {
        Self { timeout_secs: 30 }
    }
}

impl Net {
    pub fn get(
        self,
        url: &str,
        redirect: bool,
        download: bool,
    ) -> Result<ureq::http::Response<ureq::Body>> {
        self.response(url, redirect, download, false)
    }

    fn response(
        self,
        url: &str,
        redirect: bool,
        download: bool,
        headers_only: bool,
    ) -> Result<ureq::http::Response<ureq::Body>> {
        let mut attempt = 1;
        loop {
            match self.request(url, redirect, download, headers_only) {
                Err((_, true)) if attempt < ATTEMPTS => {
                    thread::sleep(Duration::from_secs(attempt.into()));
                    attempt += 1;
                }
                done => return done.map_err(|(err, _)| err),
            }
        }
    }

    /// One try, and whether another one can succeed.
    fn request(
        self,
        url: &str,
        redirect: bool,
        download: bool,
        headers_only: bool,
    ) -> std::result::Result<ureq::http::Response<ureq::Body>, (InstallerError, bool)> {
        let timeout = Duration::from_secs(self.timeout_secs);
        let proxy = trust::proxy(url).map_err(|err| (err, false))?;
        // The variable to name when the proxy is on the way.
        let via = proxy
            .as_ref()
            .filter(|(_, p)| {
                !url.parse::<ureq::http::Uri>()
                    .is_ok_and(|u| p.is_no_proxy(&u))
            })
            .map(|(name, _)| *name);
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .user_agent("hexu-installer")
            .proxy(proxy.map(|(_, p)| p))
            .tls_config(trust::tls())
            .max_redirects(if redirect { 10 } else { 0 })
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .timeout_global((!download).then_some(timeout))
            .timeout_resolve(Some(timeout))
            .timeout_connect(Some(timeout))
            .timeout_recv_response(Some(timeout))
            .timeout_per_read(Some(timeout))
            .build()
            .into();
        let request = if headers_only { agent.head(url) } else { agent.get(url) };
        let response = request
            .header("Connection", "close")
            .call()
            .map_err(|err| {
                let again = transient(&err);
                let host = url.split('/').nth(2).unwrap_or(url);
                let through = via.map_or(String::new(), |v| format!(" through the proxy in {v}"));
                let err = match err {
                    ureq::Error::Timeout(_) => {
                        InstallerError::new("timeout", format!("{url}: request timed out"))
                            .hint("check your network connection or proxy and retry")
                    }
                    err if untrusted(&err) => InstallerError::new(
                        "unavailable",
                        format!("the certificate of {host}{through} is not trusted"),
                    )
                    .hint(
                        "behind a proxy that inspects TLS, add its root certificate to the system store or set SSL_CERT_FILE",
                    ),
                    _ => InstallerError::new("unavailable", format!("cannot reach {host}{through}"))
                        .hint("check your network connection or proxy and retry"),
                };
                (err, again)
            })?;
        match response.status().as_u16() {
            404 => Err((
                InstallerError::new("not_found", format!("{url} was not found")),
                false,
            )),
            code @ (403 | 429) => Err((
                InstallerError::new("unavailable", format!("{url}: HTTP {code}")).hint(
                    "GitHub may be limiting requests from this network; wait a few minutes and retry",
                ),
                false,
            )),
            code if code >= 400 => Err((
                InstallerError::new("unavailable", format!("{url}: HTTP {code}"))
                    .hint("try again later"),
                code == 408 || code >= 500,
            )),
            _ => Ok(response),
        }
    }

    pub fn fetch_checksum(self, repo: &str, tag: &str, asset: &str) -> Result<String> {
        let addr = release_url(repo, tag, &format!("{asset}.sha256"));
        let mut response = self.get(&addr, true, false)?;
        let body = response.body_mut().read_to_string().map_err(|err| {
            if matches!(err, ureq::Error::Timeout(_)) {
                InstallerError::new("timeout", format!("{addr}: checksum request timed out"))
                    .hint("try again")
            } else {
                InstallerError::new("unavailable", format!("{addr}: connection dropped"))
                    .hint("try again")
            }
        })?;
        let sum = body.split_whitespace().next().unwrap_or("");
        if sum.len() != 64 || !sum.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(InstallerError::new(
                "checksum",
                format!("invalid SHA-256 checksum for {asset}"),
            ));
        }
        Ok(sum.to_lowercase())
    }

    pub fn optional_checksum(self, repo: &str, tag: &str, asset: &str) -> Result<Option<String>> {
        match self.fetch_checksum(repo, tag, asset) {
            Err(err) if err.kind == "not_found" => Ok(None),
            other => other.map(Some),
        }
    }

    fn asset_exists(self, repo: &str, tag: &str, asset: &str) -> Result<bool> {
        match self.response(&release_url(repo, tag, asset), true, false, true) {
            Ok(_) => Ok(true),
            Err(err) if err.kind == "not_found" => Ok(false),
            Err(err) => Err(err),
        }
    }

    pub fn fetch_releases_api(self, repo: &str) -> Option<Vec<Json>> {
        let api = api_base();
        let mut response = self
            .get(
                &format!("{api}/repos/{repo}/releases?per_page=100"),
                true,
                false,
            )
            .ok()?;
        serde_json::from_reader(response.body_mut().as_reader().take(32 * 1024 * 1024)).ok()
    }

    pub fn fetch_latest_tag(self, repo: &str) -> Result<String> {
        let addr = format!("{}/{repo}/releases/latest", github_base());
        let response = self.get(&addr, false, false)?;
        response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit_once("/releases/tag/"))
            .map(|(_, tag)| tag.to_owned())
            .filter(|t| safe_tag(t))
            .ok_or_else(|| {
                InstallerError::new(
                    "not_found",
                    format!("{addr}: no release found (HTTP {})", response.status().as_u16()),
                )
            })
    }

    pub fn discover_releases(self) -> Result<DiscoveredReleases> {
        let (cli_list, cli_latest, ui_list, ui_latest, srv_list, srv_latest) = thread::scope(|s| {
            let cli_api = s.spawn(|| self.fetch_releases_api(CLI_REPO));
            let cli_lat = s.spawn(|| self.fetch_latest_tag(CLI_REPO));
            let ui_api = s.spawn(|| ui_asset().and_then(|_| self.fetch_releases_api(UI_REPO)));
            let ui_lat = s.spawn(|| ui_asset().map(|_| self.fetch_latest_tag(UI_REPO)));
            let srv_api = s.spawn(|| self.fetch_releases_api(SERVER_REPO));
            let srv_lat = s.spawn(|| self.fetch_latest_tag(SERVER_REPO));
            (
                cli_api.join().unwrap(),
                cli_lat.join().unwrap(),
                ui_api.join().unwrap(),
                ui_lat.join().unwrap(),
                srv_api.join().unwrap(),
                srv_lat.join().unwrap(),
            )
        });

        let (cli_latest, cli_err) = match cli_latest {
            Ok(tag) => (Some(tag), None),
            Err(err) => (None, Some(err)),
        };
        let ui_latest = ui_latest.and_then(|r| r.ok());
        let srv_latest = srv_latest.ok();

        if cli_list.is_none()
            && cli_latest.is_none()
            && ui_list.is_none()
            && ui_latest.is_none()
            && srv_list.is_none()
            && srv_latest.is_none()
        {
            return Err(cli_err.unwrap_or_else(|| {
                InstallerError::new("unavailable", "could not reach GitHub Releases")
                    .hint("check your network connection and retry")
            }));
        }

        let cli_list = cli_list.unwrap_or_default();
        let cli_name = hexu_asset();
        let mut hexu = select_from_list(&cli_list, &cli_name, "hexu").map(|tag| ReleaseTarget {
            repo: CLI_REPO.to_owned(),
            tag: tag.to_owned(),
            asset: cli_name.clone(),
        });
        if hexu.is_none()
            && let Some(tag) = cli_latest.as_deref()
            && self.optional_checksum(CLI_REPO, tag, &cli_name)?.is_some()
            && self.asset_exists(CLI_REPO, tag, &cli_name)?
        {
            hexu = Some(ReleaseTarget {
                repo: CLI_REPO.to_owned(),
                tag: tag.to_owned(),
                asset: cli_name.clone(),
            });
        }

        let ui_list = ui_list.unwrap_or_default();
        let mut ui = ui_asset().and_then(|(asset, _)| {
            select_from_list(&ui_list, asset, "ui").map(|tag| ReleaseTarget {
                repo: UI_REPO.to_owned(),
                tag: tag.to_owned(),
                asset: asset.to_owned(),
            })
        });
        if ui.is_none()
            && let Some((asset, _)) = ui_asset()
            && let Some(tag) = ui_latest.as_deref().filter(|tag| is_ui_tag(tag))
            && self.optional_checksum(UI_REPO, tag, asset)?.is_some()
            && self.asset_exists(UI_REPO, tag, asset)?
        {
            ui = Some(ReleaseTarget {
                repo: UI_REPO.to_owned(),
                tag: tag.to_owned(),
                asset: asset.to_owned(),
            });
        }

        let srv_list = srv_list.unwrap_or_default();
        let daemon_candidates = daemon_asset_candidates();
        let mut daemon = select_daemon_from_list(&srv_list, &daemon_candidates);

        if daemon.is_none()
            && let Some(tag) = srv_latest.as_deref().filter(|t| is_server_tag(t))
        {
            for asset in &daemon_candidates {
                if self.optional_checksum(SERVER_REPO, tag, asset)?.is_some()
                    && self.asset_exists(SERVER_REPO, tag, asset)?
                {
                    daemon = Some(ReleaseTarget {
                        repo: SERVER_REPO.to_owned(),
                        tag: tag.to_owned(),
                        asset: asset.clone(),
                    });
                    break;
                }
            }
        }

        Ok(DiscoveredReleases { hexu, ui, daemon })
    }

    pub fn download_verified(
        self,
        repo: &str,
        tag: &str,
        asset: &str,
        expected_sha256: &str,
        dest: &Path,
        cancelled: &AtomicBool,
        mut on_progress: impl FnMut(DownloadProgress),
    ) -> Result {
        let addr = release_url(repo, tag, asset);
        self.retry_download(&addr, asset, expected_sha256, dest, cancelled, &mut on_progress)
    }

    #[cfg(test)]
    fn download_from(self, addr: &str, asset: &str, expected_sha256: &str, dest: &Path) -> Result {
        let cancelled = AtomicBool::new(false);
        self.retry_download(addr, asset, expected_sha256, dest, &cancelled, &mut |_| {})
    }

    fn retry_download(
        self,
        addr: &str,
        asset: &str,
        expected_sha256: &str,
        dest: &Path,
        cancelled: &AtomicBool,
        on_progress: &mut impl FnMut(DownloadProgress),
    ) -> Result {
        let mut attempt = 1;
        loop {
            let done =
                self.receive(addr, asset, expected_sha256, dest, cancelled, on_progress);
            // Only a broken or damaged transfer is worth starting again.
            match done {
                Err(err)
                    if attempt < ATTEMPTS
                        && matches!(err.kind, "timeout" | "unavailable" | "checksum") =>
                {
                    match fs::remove_file(dest) {
                        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
                        _ => {}
                    }
                    thread::sleep(Duration::from_secs(attempt.into()));
                    attempt += 1;
                }
                done => return done,
            }
        }
    }

    fn receive(
        self,
        addr: &str,
        asset: &str,
        expected_sha256: &str,
        dest: &Path,
        cancelled: &AtomicBool,
        on_progress: &mut impl FnMut(DownloadProgress),
    ) -> Result {
        if cancelled.load(Ordering::Relaxed) {
            return Err(InstallerError::cancelled());
        }
        let mut response = self.get(addr, true, true)?;
        let total = response
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
            .filter(|&n| n > 0);
        let mut reader = response.body_mut().as_reader();
        let mut file = fs::File::create_new(dest)?;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 65536];
        let mut downloaded: u64 = 0;
        let started = Instant::now();
        let mut last_emit = Instant::now() - Duration::from_secs(1);

        on_progress(DownloadProgress {
            downloaded: 0,
            total,
            bytes_per_sec: 0.0,
        });

        loop {
            if cancelled.load(Ordering::Relaxed) {
                return Err(InstallerError::cancelled());
            }
            let n = reader.read(&mut buf).map_err(|err| {
                if err.kind() == io::ErrorKind::TimedOut {
                    InstallerError::new("timeout", format!("{asset}: download timed out"))
                        .hint("check your connection and retry")
                } else {
                    InstallerError::new("unavailable", format!("{asset}: connection dropped"))
                        .hint("check your connection and retry")
                }
            })?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            file.write_all(&buf[..n])?;
            downloaded += n as u64;
            let now = Instant::now();
            if now.duration_since(last_emit) >= Duration::from_millis(33) {
                let elapsed = now.duration_since(started).as_secs_f64().max(0.001);
                on_progress(DownloadProgress {
                    downloaded,
                    total,
                    bytes_per_sec: downloaded as f64 / elapsed,
                });
                last_emit = now;
            }
        }

        let elapsed = started.elapsed().as_secs_f64().max(0.001);
        on_progress(DownloadProgress {
            downloaded,
            total: total.or(Some(downloaded)),
            bytes_per_sec: downloaded as f64 / elapsed,
        });

        if cancelled.load(Ordering::Relaxed) {
            return Err(InstallerError::cancelled());
        }

        let actual = format!("{:x}", hasher.finalize());
        if actual != expected_sha256 {
            return Err(InstallerError::new(
                "checksum",
                format!("SHA-256 checksum mismatch for {asset}"),
            )
            .hint("the download may be corrupted or tampered with; retry to download again"));
        }

        file.sync_all()?;
        fs_ops::set_mode(dest, 0o755)?;
        Ok(())
    }
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut hasher = Sha256::new();
    let mut file = fs::File::open(path)?;
    io::copy(&mut file, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn selects_highest_release_per_track_and_ignores_drafts() {
        let list = json!([
            {"tag_name": "hexu-v1.0.0", "draft": false, "prerelease": false, "assets": [{"name": "hexu-windows-x64.exe"}]},
            {"tag_name": "hexu-v1.0.0-10", "draft": false, "prerelease": false, "assets": [{"name": "hexu-windows-x64.exe"}]},
            {"tag_name": "hexu-v1.0.0-2", "draft": false, "prerelease": false, "assets": [{"name": "hexu-windows-x64.exe"}]},
            {"tag_name": "hexu-v2.0.0", "draft": true, "prerelease": false, "assets": [{"name": "hexu-windows-x64.exe"}]},
            {"tag_name": "hexu-ui-v1.2.0", "draft": false, "prerelease": false, "assets": [{"name": "hexu-ui-windows-x64.exe"}]},
            {"tag_name": "hexu-server-v0.23.2-1", "draft": false, "prerelease": false, "assets": [{"name": "hexu-server-windows-x64.exe"}, {"name": "hexud-windows-x64.exe"}]},
            {"tag_name": "v0.23.2-hexu-2", "draft": false, "prerelease": false, "assets": [{"name": "hexu-ui-windows-x64.exe"}, {"name": "hexud-windows-x64.exe"}]},
            {"tag_name": "v0.24.0-hexu-1", "draft": false, "prerelease": true, "assets": [{"name": "hexud-windows-x64.exe"}]}
        ]);
        let entries = list.as_array().unwrap();
        assert_eq!(
            select_from_list(entries, "hexu-windows-x64.exe", "hexu"),
            Some("hexu-v1.0.0-10")
        );
        assert_eq!(
            select_from_list(entries, "hexu-ui-windows-x64.exe", "ui"),
            Some("hexu-ui-v1.2.0")
        );
        assert_eq!(
            select_from_list(entries, "hexu-server-windows-x64.exe", "daemon"),
            Some("hexu-server-v0.23.2-1")
        );
        let candidates = vec![
            "hexu-server-windows-x64.exe".to_owned(),
            "hexud-windows-x64.exe".to_owned(),
        ];
        assert_eq!(
            select_daemon_from_list(entries, &candidates),
            Some(ReleaseTarget {
                repo: SERVER_REPO.to_owned(),
                tag: "hexu-server-v0.23.2-1".to_owned(),
                asset: "hexu-server-windows-x64.exe".to_owned(),
            })
        );
        let legacy_only = json!([
            {"tag_name": "v0.23.2-hexu-2", "draft": false, "prerelease": false, "assets": [{"name": "hexud-windows-x64.exe"}]}
        ]);
        assert_eq!(
            select_daemon_from_list(legacy_only.as_array().unwrap(), &candidates),
            Some(ReleaseTarget {
                repo: SERVER_REPO.to_owned(),
                tag: "v0.23.2-hexu-2".to_owned(),
                asset: "hexud-windows-x64.exe".to_owned(),
            })
        );
    }

    #[test]
    fn a_broken_or_damaged_download_is_tried_again() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = format!("http://{}/file", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            // A transfer that ends early, a damaged one, then the whole file.
            for reply in [&b"pro"[..], b"progrXm", b"program"] {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = stream.read(&mut [0; 4096]).unwrap();
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\nConnection: close\r\n\r\n")
                    .unwrap();
                stream.write_all(reply).unwrap();
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("file");
        let sum = format!("{:x}", Sha256::digest(b"program"));
        let net = Net::default();
        net.download_from(&addr, "file", &sum, &dest).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"program");
        server.join().unwrap();
    }

    #[test]
    fn rejects_unsafe_tags() {
        assert!(!safe_tag(""));
        assert!(!safe_tag("."));
        assert!(!safe_tag(".."));
        assert!(!safe_tag("v1/../../etc"));
        assert!(safe_tag("hexu-v0.23.2-1"));
    }
}
