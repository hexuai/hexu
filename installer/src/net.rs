#![forbid(unsafe_code)]

use super::{
    backoff::{BackoffPolicy, MIN_BACKOFF_DELAY, RetryState, seed_from_str},
    core_services,
    fs_ops::{self, EXE, InstallerError, Result, sanitize_url_for_error},
    trust,
};
use hexu_network::policy as net_policy;
use hexu_updates_selection_api::{
    AssetLookupOutcome, NextAssetAction, PackageFeed, ReleaseCandidate, ReleaseChannel,
    ReleaseComponent, UpdatesSelectionService,
};
use serde_json::Value as Json;
use sha2::{Digest, Sha256};
use std::{
    cmp::Ordering as CmpOrdering,
    env, fs,
    io::{self, Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub const CLI_REPO: &str = "hexuai/hexu-cli";
pub const UI_REPO: &str = "hexuai/hexu-ui";
pub const SERVER_REPO: &str = "hexuai/hexu-server";
pub const PACKAGES_REPO: &str = "hexuai/hexu";

pub fn is_desktop_package(asset: &str) -> bool {
    core_services::updates_selection().package_feed(asset) == PackageFeed::PackagesRepo
}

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
    [format!("hexu-server-{h}{EXE}"), format!("hexud-{h}{EXE}")]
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

pub use hexu_updates_selection_api::{
    compare_release_rank, compare_release_tags, is_canonical_component_tag, is_hexu_tag,
    is_installer_tag, is_packages_tag, is_safe_tag as safe_tag, is_server_tag, is_ui_tag,
    is_valid_release_tag,
};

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

fn track_component(track: &str) -> ReleaseComponent {
    match track {
        "hexu" | "cli" => ReleaseComponent::Cli,
        "packages" => ReleaseComponent::Packages,
        "ui" => ReleaseComponent::Ui,
        "installer" => ReleaseComponent::Installer,
        "any" => ReleaseComponent::Any,
        _ => ReleaseComponent::Server,
    }
}

pub(crate) fn select_from_list_with<'a>(
    svc: &dyn UpdatesSelectionService,
    list: &'a [Json],
    asset: &str,
    track: &str,
) -> Option<&'a str> {
    let candidates: Vec<ReleaseCandidate<'a>> = list
        .iter()
        .filter_map(|j| {
            let tag = j["tag_name"].as_str()?;
            Some(ReleaseCandidate {
                tag,
                draft: j["draft"] == true,
                prerelease: j["prerelease"] == true,
                has_required_asset: j["assets"]
                    .as_array()
                    .is_some_and(|arr| arr.iter().any(|a| a["name"] == asset)),
            })
        })
        .collect();
    svc.select_release_for_component(&candidates, ReleaseChannel::Stable, track_component(track))
}

pub fn select_from_list<'a>(list: &'a [Json], asset: &str, track: &str) -> Option<&'a str> {
    select_from_list_with(core_services::updates_selection(), list, asset, track)
}

pub(crate) fn select_ui_from_lists_with(
    svc: &dyn UpdatesSelectionService,
    pkg_list: &[Json],
    ui_list: &[Json],
    asset: &str,
) -> Option<ReleaseTarget> {
    let pkg_target = (svc.package_feed(asset) == PackageFeed::PackagesRepo)
        .then(|| select_from_list_with(svc, pkg_list, asset, "packages"))
        .flatten()
        .map(|tag| ReleaseTarget {
            repo: PACKAGES_REPO.to_owned(),
            tag: tag.to_owned(),
            asset: asset.to_owned(),
        });
    let ui_target = select_from_list_with(svc, ui_list, asset, "ui").map(|tag| ReleaseTarget {
        repo: UI_REPO.to_owned(),
        tag: tag.to_owned(),
        asset: asset.to_owned(),
    });
    match (pkg_target, ui_target) {
        (Some(pkg), Some(own)) => {
            if compare_release_rank(&own.tag, &pkg.tag) == Some(CmpOrdering::Greater) {
                Some(own)
            } else {
                Some(pkg)
            }
        }
        (pkg, own) => pkg.or(own),
    }
}

pub fn select_ui_from_lists(
    pkg_list: &[Json],
    ui_list: &[Json],
    asset: &str,
) -> Option<ReleaseTarget> {
    select_ui_from_lists_with(core_services::updates_selection(), pkg_list, ui_list, asset)
}

fn classify_optional_lookup(res: &Result<Option<String>>) -> AssetLookupOutcome {
    match res {
        Ok(Some(_)) => AssetLookupOutcome::Found,
        Ok(None) => AssetLookupOutcome::NotFound,
        Err(err) if err.kind == "checksum" => AssetLookupOutcome::IntegrityError,
        Err(_) => AssetLookupOutcome::TransientError,
    }
}

pub(crate) fn resolve_ui_latest_fallback_with(
    svc: &dyn UpdatesSelectionService,
    asset: &str,
    tag: &str,
    mut has_checksum: impl FnMut(&str, &str, &str) -> Result<Option<String>>,
) -> Result<Option<ReleaseTarget>> {
    if !safe_tag(tag) {
        return Ok(None);
    }
    if svc.package_feed(asset) == PackageFeed::PackagesRepo
        && let Some(ver) = tag.strip_prefix("hexu-ui-v")
    {
        let pkg_tag = format!("hexu-packages-v{ver}");
        let res = has_checksum(PACKAGES_REPO, &pkg_tag, asset);
        let outcome = classify_optional_lookup(&res);
        match svc.next_asset_source(PackageFeed::PackagesRepo, outcome) {
            NextAssetAction::UseResult => {
                return Ok(Some(ReleaseTarget {
                    repo: PACKAGES_REPO.to_owned(),
                    tag: pkg_tag,
                    asset: asset.to_owned(),
                }));
            }
            NextAssetAction::FallbackLegacyUi => {}
            NextAssetAction::SurfaceError => return res.map(|_| None),
        }
    }
    let res = has_checksum(UI_REPO, tag, asset);
    let outcome = classify_optional_lookup(&res);
    match svc.next_asset_source(PackageFeed::LegacyUiRepo, outcome) {
        NextAssetAction::UseResult => Ok(Some(ReleaseTarget {
            repo: UI_REPO.to_owned(),
            tag: tag.to_owned(),
            asset: asset.to_owned(),
        })),
        NextAssetAction::SurfaceError | NextAssetAction::FallbackLegacyUi => res.map(|_| None),
    }
}

pub fn resolve_ui_latest_fallback(
    asset: &str,
    tag: &str,
    has_checksum: impl FnMut(&str, &str, &str) -> Result<Option<String>>,
) -> Result<Option<ReleaseTarget>> {
    resolve_ui_latest_fallback_with(core_services::updates_selection(), asset, tag, has_checksum)
}

pub(crate) fn select_daemon_from_list_with(
    svc: &dyn UpdatesSelectionService,
    list: &[Json],
    candidates: &[String],
) -> Option<ReleaseTarget> {
    let mut release_candidates = Vec::with_capacity(list.len());
    let mut matched_assets = Vec::with_capacity(list.len());
    for j in list {
        let Some(tag) = j["tag_name"].as_str() else {
            continue;
        };
        let asset = j["assets"].as_array().and_then(|assets| {
            candidates
                .iter()
                .find(|cand| assets.iter().any(|a| a["name"] == cand.as_str()))
                .map(String::as_str)
        });
        release_candidates.push(ReleaseCandidate {
            tag,
            draft: j["draft"] == true,
            prerelease: j["prerelease"] == true,
            has_required_asset: asset.is_some(),
        });
        matched_assets.push(asset);
    }
    let chosen = svc.select_release_for_component(
        &release_candidates,
        ReleaseChannel::Stable,
        ReleaseComponent::Server,
    )?;
    let asset = release_candidates
        .iter()
        .zip(matched_assets)
        .find_map(|(cand, asset)| {
            (cand.tag == chosen && cand.is_eligible(ReleaseChannel::Stable))
                .then_some(asset)
                .flatten()
        })?;
    Some(ReleaseTarget {
        repo: SERVER_REPO.to_owned(),
        tag: chosen.to_owned(),
        asset: asset.to_owned(),
    })
}

pub fn select_daemon_from_list(list: &[Json], candidates: &[String]) -> Option<ReleaseTarget> {
    select_daemon_from_list_with(core_services::updates_selection(), list, candidates)
}

/// How often a request or download is tried when the connection fails.
const ATTEMPTS: u32 = 3;

/// Maximum number of HTTP redirects followed for a single request.
pub const MAX_REDIRECTS: usize = 10;

/// Maximum response body size accepted for `.sha256` checksum sidecars (16 KiB).
pub const MAX_CHECKSUM_BYTES: u64 = 16 * 1024;

/// Maximum response body size accepted for GitHub Releases API JSON payloads (32 MiB).
pub const MAX_API_RESPONSE_BYTES: u64 = 32 * 1024 * 1024;

/// Maximum response body size accepted for downloaded release binaries/packages (512 MiB).
pub const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;

/// Bounded exponential retry backoff for HTTP requests and downloads,
/// matching `hexu-network::BackoffPolicy::default()` (`250ms -> 30s` cap, `2000 bps` jitter).
pub const HTTP_RETRY_BACKOFF: BackoffPolicy = BackoffPolicy {
    initial_delay: Duration::from_millis(250),
    max_delay: Duration::from_secs(30),
    max_attempts: Some(ATTEMPTS),
    jitter_ratio_bps: 2_000,
};

/// Upper bound applied to server-supplied `Retry-After` delays.
pub const MAX_RETRY_AFTER_DELAY: Duration = HTTP_RETRY_BACKOFF.max_delay;

/// Whether a failed HTTP status or I/O error should be retried or fail immediately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryClass {
    Retryable,
    FailFast,
}

/// Zero-allocation HTTP status classifier aligned with `hexu-network::policy`.
///
/// Retries `408`, `429`, and `500..=599`; fails fast on `400`, `401`, `403`, `404`, and all other
/// `4xx` / non-5xx codes.
pub const fn classify_http_status(status: u16) -> RetryClass {
    if status <= 599 && net_policy::is_retryable_error_kind(net_policy::ERROR_KIND_HTTP, status) {
        RetryClass::Retryable
    } else {
        RetryClass::FailFast
    }
}

/// Zero-allocation transient I/O error classifier.
pub const fn classify_io_error_kind(kind: io::ErrorKind) -> RetryClass {
    match kind {
        io::ErrorKind::TimedOut
        | io::ErrorKind::Interrupted
        | io::ErrorKind::UnexpectedEof
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted
        | io::ErrorKind::BrokenPipe
        | io::ErrorKind::WouldBlock => RetryClass::Retryable,
        _ => RetryClass::FailFast,
    }
}

/// Zero-allocation byte-limit predicate.
pub const fn check_response_byte_limit(bytes: u64, limit: u64) -> bool {
    bytes <= limit
}

fn parse_two_digits(bytes: &[u8]) -> Option<u32> {
    if bytes.len() != 2 || !bytes[0].is_ascii_digit() || !bytes[1].is_ascii_digit() {
        return None;
    }
    Some(u32::from(bytes[0] - b'0') * 10 + u32::from(bytes[1] - b'0'))
}

fn parse_four_digits(bytes: &[u8]) -> Option<i32> {
    if bytes.len() != 4 || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(
        i32::from(bytes[0] - b'0') * 1000
            + i32::from(bytes[1] - b'0') * 100
            + i32::from(bytes[2] - b'0') * 10
            + i32::from(bytes[3] - b'0'),
    )
}

fn parse_month(bytes: &[u8]) -> Option<u32> {
    match bytes {
        b"Jan" => Some(1),
        b"Feb" => Some(2),
        b"Mar" => Some(3),
        b"Apr" => Some(4),
        b"May" => Some(5),
        b"Jun" => Some(6),
        b"Jul" => Some(7),
        b"Aug" => Some(8),
        b"Sep" => Some(9),
        b"Oct" => Some(10),
        b"Nov" => Some(11),
        b"Dec" => Some(12),
        _ => None,
    }
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Converts a Gregorian civil date (`year >= 1970`) into days since `1970-01-01`.
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parses an RFC 9110 `Retry-After` header value (delta-seconds or IMF-fixdate) relative to
/// `now_unix_secs` with zero heap allocations.
pub fn parse_retry_after_at(header_value: &str, now_unix_secs: u64) -> Option<Duration> {
    let trimmed = header_value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bytes = trimmed.as_bytes();
    if bytes.iter().all(u8::is_ascii_digit) {
        let mut secs = 0u64;
        for &b in bytes {
            secs = secs.saturating_mul(10).saturating_add(u64::from(b - b'0'));
        }
        return Some(Duration::from_secs(secs));
    }

    // IMF-fixdate format: "Sun, 06 Nov 1994 08:49:37 GMT" (exactly 29 ASCII bytes).
    if bytes.len() != 29
        || &bytes[3..5] != b", "
        || bytes[7] != b' '
        || bytes[11] != b' '
        || bytes[16] != b' '
        || bytes[19] != b':'
        || bytes[22] != b':'
        || &bytes[25..29] != b" GMT"
    {
        return None;
    }
    match &bytes[0..3] {
        b"Mon" | b"Tue" | b"Wed" | b"Thu" | b"Fri" | b"Sat" | b"Sun" => {}
        _ => return None,
    }
    let day = parse_two_digits(&bytes[5..7])?;
    let month = parse_month(&bytes[8..11])?;
    let year = parse_four_digits(&bytes[12..16])?;
    let hour = parse_two_digits(&bytes[17..19])?;
    let minute = parse_two_digits(&bytes[20..22])?;
    let second = parse_two_digits(&bytes[23..25])?;
    if year < 1970
        || day == 0
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    if days < 0 {
        return None;
    }
    let target_secs = (days as u64)
        .saturating_mul(86_400)
        .saturating_add(u64::from(hour) * 3_600)
        .saturating_add(u64::from(minute) * 60)
        .saturating_add(u64::from(second));
    Some(Duration::from_secs(
        target_secs.saturating_sub(now_unix_secs),
    ))
}

/// Parses an RFC 9110 `Retry-After` header value using the current wall clock.
pub fn parse_retry_after(header_value: &str) -> Option<Duration> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    parse_retry_after_at(header_value, now)
}

/// Combines a `hexu-network` backoff delay with an optional server `Retry-After` duration,
/// clamping the result strictly into `[MIN_BACKOFF_DELAY, effective_cap(max_delay)]`.
pub fn clamp_retry_delay(
    backoff_delay: Duration,
    retry_after: Option<Duration>,
    max_delay: Duration,
) -> Duration {
    let max_delay_ns = max_delay.as_nanos();
    let clamped_backoff = net_policy::effective_floor_ns(backoff_delay.as_nanos(), max_delay_ns);
    let effective_ns = match retry_after {
        Some(ra) => {
            clamped_backoff.max(net_policy::effective_floor_ns(ra.as_nanos(), max_delay_ns))
        }
        None => clamped_backoff,
    };
    let secs = (effective_ns / 1_000_000_000).min(u64::MAX as u128) as u64;
    let nanos = (effective_ns % 1_000_000_000) as u32;
    Duration::new(secs, nanos).max(MIN_BACKOFF_DELAY)
}

/// Outcome of a single attempt driven by [`run_retry_schedule_with`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttemptOutcome<T, E> {
    Ok(T),
    Retryable {
        error: E,
        retry_after: Option<Duration>,
    },
    FailFast(E),
}

/// Executes `attempt` under a bounded `hexu-network` retry policy with deterministic jitter and
/// clamped `Retry-After` support.
pub fn run_retry_schedule_with<T, E>(
    policy: BackoffPolicy,
    jitter_seed: u64,
    mut attempt: impl FnMut(u32) -> AttemptOutcome<T, E>,
    mut sleep_fn: impl FnMut(Duration),
) -> std::result::Result<T, E> {
    let mut retry = RetryState::new(policy, jitter_seed);
    loop {
        let idx = retry.attempts();
        match attempt(idx) {
            AttemptOutcome::Ok(value) => return Ok(value),
            AttemptOutcome::FailFast(err) => return Err(err),
            AttemptOutcome::Retryable { error, retry_after } => {
                let Some(backoff_delay) = retry.next_delay() else {
                    return Err(error);
                };
                let delay = clamp_retry_delay(backoff_delay, retry_after, policy.max_delay);
                sleep_fn(delay);
            }
        }
    }
}

/// Why a redirect target was rejected by [`validate_redirect_target`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RedirectRejectReason {
    InvalidUrl,
    EmbeddedCredentials,
    DisallowedScheme,
    SchemeDowngrade,
    DisallowedHost,
    TooManyRedirects,
}

fn is_valid_host_chars(host: &str) -> bool {
    if host.is_empty() {
        return false;
    }
    if host.starts_with('[') {
        return host.ends_with(']')
            && host.len() > 2
            && host[1..host.len() - 1]
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.');
    }
    host.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
        && !host.starts_with('.')
        && !host.ends_with('.')
        && !host.contains("..")
}

fn split_authority_host(authority: &str) -> std::result::Result<&str, RedirectRejectReason> {
    if authority.is_empty() {
        return Err(RedirectRejectReason::InvalidUrl);
    }
    if authority.contains('@') {
        return Err(RedirectRejectReason::EmbeddedCredentials);
    }
    let host = if authority.starts_with('[') {
        let end = authority
            .find(']')
            .ok_or(RedirectRejectReason::InvalidUrl)?;
        let rest = &authority[end + 1..];
        if !rest.is_empty() {
            let port = rest
                .strip_prefix(':')
                .ok_or(RedirectRejectReason::InvalidUrl)?;
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return Err(RedirectRejectReason::InvalidUrl);
            }
        }
        &authority[..=end]
    } else if let Some((h, port)) = authority.rsplit_once(':') {
        if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
            return Err(RedirectRejectReason::InvalidUrl);
        }
        h
    } else {
        authority
    };
    if !is_valid_host_chars(host) {
        return Err(RedirectRejectReason::InvalidUrl);
    }
    Ok(host)
}

fn parse_http_scheme_and_host(
    url: &str,
) -> std::result::Result<(&str, &str), RedirectRejectReason> {
    if url.is_empty()
        || url
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return Err(RedirectRejectReason::InvalidUrl);
    }
    let (scheme, after_scheme) = url
        .split_once("://")
        .ok_or(RedirectRejectReason::InvalidUrl)?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(RedirectRejectReason::DisallowedScheme);
    }
    let authority_end = after_scheme
        .bytes()
        .position(|b| matches!(b, b'/' | b'?' | b'#'))
        .unwrap_or(after_scheme.len());
    let host = split_authority_host(&after_scheme[..authority_end])?;
    Ok((scheme, host))
}

fn is_github_release_host(host: &str) -> bool {
    const EXACT: &[&str] = &[
        "github.com",
        "api.github.com",
        "codeload.github.com",
        "uploads.github.com",
        "raw.githubusercontent.com",
        "objects.githubusercontent.com",
        "release-assets.githubusercontent.com",
        "github-releases.githubusercontent.com",
        "objects-origin.githubusercontent.com",
    ];
    if EXACT
        .iter()
        .any(|allowed| host.eq_ignore_ascii_case(allowed))
    {
        return true;
    }
    let suffix = ".githubusercontent.com";
    if host.len() > suffix.len() && host[host.len() - suffix.len()..].eq_ignore_ascii_case(suffix) {
        let prefix = &host[..host.len() - suffix.len()];
        return !prefix.is_empty()
            && !prefix.starts_with('.')
            && !prefix.ends_with('.')
            && !prefix.starts_with('-')
            && !prefix.ends_with('-')
            && !prefix.contains("..")
            && prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
    }
    false
}

/// Zero-allocation redirect host & scheme validator.
///
/// Enforces:
/// - Only `http`/`https` schemes (no `file://`, `ftp://`, `javascript:`, etc.)
/// - No `https` -> `http` scheme downgrade
/// - No embedded credentials (`user:pass@host`) in redirect targets
/// - Same host (case-insensitive) OR GitHub release/CDN allowlist (`github.com`,
///   `api.github.com`, `*.githubusercontent.com`) when originating from a GitHub host
pub fn validate_redirect_target(
    origin_url: &str,
    location: &str,
) -> std::result::Result<(), RedirectRejectReason> {
    if location.is_empty()
        || location
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return Err(RedirectRejectReason::InvalidUrl);
    }
    let (orig_scheme, orig_host) = parse_http_scheme_and_host(origin_url)?;

    if let Some(after_slashes) = location.strip_prefix("//") {
        let authority_end = after_slashes
            .bytes()
            .position(|b| matches!(b, b'/' | b'?' | b'#'))
            .unwrap_or(after_slashes.len());
        let target_host = split_authority_host(&after_slashes[..authority_end])?;
        if orig_host.eq_ignore_ascii_case(target_host)
            || (is_github_release_host(orig_host) && is_github_release_host(target_host))
        {
            return Ok(());
        }
        return Err(RedirectRejectReason::DisallowedHost);
    }

    if location.starts_with('/') {
        return Ok(());
    }

    if location.contains("://") {
        let (target_scheme, target_host) = parse_http_scheme_and_host(location)?;
        if orig_scheme.eq_ignore_ascii_case("https") && target_scheme.eq_ignore_ascii_case("http") {
            return Err(RedirectRejectReason::SchemeDowngrade);
        }
        if orig_host.eq_ignore_ascii_case(target_host)
            || (is_github_release_host(orig_host) && is_github_release_host(target_host))
        {
            return Ok(());
        }
        return Err(RedirectRejectReason::DisallowedHost);
    }

    // Reject non-hierarchical schemes such as `javascript:...`, `data:...`, `file:...`.
    let before_delim = location
        .bytes()
        .position(|b| matches!(b, b'/' | b'?' | b'#'))
        .unwrap_or(location.len());
    if location[..before_delim].contains(':') {
        return Err(RedirectRejectReason::DisallowedScheme);
    }
    Ok(())
}

/// Validates a redirect `Location` against `current_url` and resolves relative paths into a full
/// validated URL.
pub fn resolve_and_validate_redirect(current_url: &str, location: &str) -> Result<String> {
    if let Err(reason) = validate_redirect_target(current_url, location) {
        let detail = match reason {
            RedirectRejectReason::InvalidUrl => "server returned an invalid redirect URL",
            RedirectRejectReason::EmbeddedCredentials => {
                "server redirect contained embedded credentials"
            }
            RedirectRejectReason::DisallowedScheme => {
                "server redirect used a disallowed URL scheme"
            }
            RedirectRejectReason::SchemeDowngrade => {
                "refused insecure HTTPS-to-HTTP redirect downgrade"
            }
            RedirectRejectReason::DisallowedHost => "refused redirect to an untrusted host",
            RedirectRejectReason::TooManyRedirects => "too many redirects",
        };
        return Err(InstallerError::new("redirect_rejected", detail));
    }

    if location.contains("://") {
        return Ok(location.to_owned());
    }
    let (scheme, after_scheme) = current_url
        .split_once("://")
        .ok_or_else(|| InstallerError::new("redirect_rejected", "invalid origin URL"))?;
    if location.starts_with("//") {
        return Ok(format!("{scheme}:{location}"));
    }
    let authority_end = after_scheme
        .bytes()
        .position(|b| matches!(b, b'/' | b'?' | b'#'))
        .unwrap_or(after_scheme.len());
    let origin = &current_url[..scheme.len() + 3 + authority_end];
    if location.starts_with('/') {
        return Ok(format!("{origin}{location}"));
    }
    let path_part = &after_scheme[authority_end..];
    let path_only = path_part
        .split_once(['?', '#'])
        .map_or(path_part, |(p, _)| p);
    let base_dir = match path_only.rfind('/') {
        Some(idx) => &path_only[..=idx],
        None => "/",
    };
    Ok(format!("{origin}{base_dir}{location}"))
}

fn extract_host_for_error(url: &str) -> String {
    if let Some((_, after_scheme)) = url.split_once("://") {
        let authority_end = after_scheme
            .bytes()
            .position(|b| matches!(b, b'/' | b'?' | b'#'))
            .unwrap_or(after_scheme.len());
        let authority = &after_scheme[..authority_end];
        let host_port = authority
            .rsplit_once('@')
            .map_or(authority, |(_, rest)| rest);
        if !host_port.is_empty() {
            return host_port.to_owned();
        }
    }
    sanitize_url_for_error(url)
}

fn header_content_length(response: &ureq::http::Response<ureq::Body>) -> Option<u64> {
    response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok()?.trim().parse::<u64>().ok())
}

fn header_retry_after(response: &ureq::http::Response<ureq::Body>) -> Option<Duration> {
    response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(parse_retry_after)
}

/// Reads from `reader` into a `Vec<u8>`, failing immediately with `"response_too_large"` if the
/// stream yields more than `max_bytes`.
pub fn read_bounded_bytes(reader: &mut impl Read, max_bytes: u64, label: &str) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|err| {
            if err.kind() == io::ErrorKind::TimedOut {
                InstallerError::new("timeout", format!("{label}: request timed out"))
                    .hint("try again")
            } else {
                InstallerError::new("unavailable", format!("{label}: connection dropped"))
                    .hint("try again")
            }
        })?;
        if n == 0 {
            break;
        }
        let next = total.saturating_add(n as u64);
        if !check_response_byte_limit(next, max_bytes) {
            return Err(InstallerError::new(
                "response_too_large",
                format!("{label}: response exceeded maximum size of {max_bytes} bytes"),
            ));
        }
        out.extend_from_slice(&buf[..n]);
        total = next;
    }
    Ok(out)
}

/// Whether the connection failed on a certificate that nothing here trusts.
fn untrusted(err: &ureq::Error) -> bool {
    err.to_string().contains("certificate")
}

/// Maps an HTTP error status (`>= 400`) to an [`AttemptOutcome`], deriving the retry vs fail-fast
/// decision uniformly from [`classify_http_status`] (`hexu-network::policy::is_retryable_error_kind`).
fn classify_http_error_outcome<T>(
    code: u16,
    safe_url: &str,
    retry_after: Option<Duration>,
) -> AttemptOutcome<T, InstallerError> {
    let retry_class = classify_http_status(code);
    let error = match code {
        400 => InstallerError::new("bad_request", format!("{safe_url}: HTTP 400")),
        401 => InstallerError::new("unauthorized", format!("{safe_url}: HTTP 401")),
        403 => InstallerError::new("forbidden", format!("{safe_url}: HTTP 403")).hint(
            "GitHub may be limiting requests from this network; wait a few minutes and retry",
        ),
        404 => InstallerError::new("not_found", format!("{safe_url} was not found")),
        429 => InstallerError::new("unavailable", format!("{safe_url}: HTTP 429")).hint(
            "GitHub may be limiting requests from this network; wait a few minutes and retry",
        ),
        _ => match retry_class {
            RetryClass::Retryable => {
                InstallerError::new("unavailable", format!("{safe_url}: HTTP {code}"))
                    .hint("try again later")
            }
            RetryClass::FailFast => {
                InstallerError::new("client_error", format!("{safe_url}: HTTP {code}"))
            }
        },
    };
    match retry_class {
        RetryClass::Retryable => AttemptOutcome::Retryable { error, retry_after },
        RetryClass::FailFast => AttemptOutcome::FailFast(error),
    }
}

/// Whether asking again can help. A refused, unknown, or untrusted address fails fast.
fn transient(err: &ureq::Error) -> bool {
    match err {
        err if untrusted(err) => false,
        ureq::Error::Timeout(_) => true,
        ureq::Error::Io(err) => classify_io_error_kind(err.kind()) == RetryClass::Retryable,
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
        run_retry_schedule_with(
            HTTP_RETRY_BACKOFF,
            seed_from_str(url),
            |_| self.request(url, redirect, download),
            thread::sleep,
        )
    }

    fn call_once(
        self,
        url: &str,
        download: bool,
    ) -> AttemptOutcome<ureq::http::Response<ureq::Body>, InstallerError> {
        let timeout = Duration::from_secs(self.timeout_secs);
        let proxy = match trust::proxy(url) {
            Ok(proxy) => proxy,
            Err(err) => return AttemptOutcome::FailFast(err),
        };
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
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .timeout_global((!download).then_some(timeout))
            .timeout_resolve(Some(timeout))
            .timeout_connect(Some(timeout))
            .timeout_recv_response(Some(timeout))
            .timeout_per_read(Some(timeout))
            .build()
            .into();
        match agent.get(url).header("Connection", "close").call() {
            Ok(response) => AttemptOutcome::Ok(response),
            Err(err) => {
                let retryable = transient(&err);
                let host = extract_host_for_error(url);
                let safe_url = sanitize_url_for_error(url);
                let through = via.map_or(String::new(), |v| format!(" through the proxy in {v}"));
                let installer_err = match err {
                    ureq::Error::Timeout(_) => {
                        InstallerError::new("timeout", format!("{safe_url}: request timed out"))
                            .hint("check your network connection or proxy and retry")
                    }
                    err if untrusted(&err) => InstallerError::new(
                        "tls",
                        format!("the certificate of {host}{through} is not trusted"),
                    )
                    .hint(
                        "behind a proxy that inspects TLS, add its root certificate to the system store or set SSL_CERT_FILE",
                    ),
                    _ => InstallerError::new("unavailable", format!("cannot reach {host}{through}"))
                        .hint("check your network connection or proxy and retry"),
                };
                if retryable {
                    AttemptOutcome::Retryable {
                        error: installer_err,
                        retry_after: None,
                    }
                } else {
                    AttemptOutcome::FailFast(installer_err)
                }
            }
        }
    }

    /// Performs one HTTP attempt (following up to [`MAX_REDIRECTS`] validated hops when
    /// `redirect` is true) and classifies the outcome for the retry scheduler.
    fn request(
        self,
        url: &str,
        redirect: bool,
        download: bool,
    ) -> AttemptOutcome<ureq::http::Response<ureq::Body>, InstallerError> {
        let mut current_url = url.to_owned();
        let mut hops = 0usize;

        let response = loop {
            let response = match self.call_once(&current_url, download) {
                AttemptOutcome::Ok(resp) => resp,
                other => return other,
            };
            let code = response.status().as_u16();
            if redirect && matches!(code, 301 | 302 | 303 | 307 | 308) {
                if hops >= MAX_REDIRECTS {
                    return AttemptOutcome::FailFast(InstallerError::new(
                        "redirect_rejected",
                        format!(
                            "{}: too many redirects",
                            sanitize_url_for_error(&current_url)
                        ),
                    ));
                }
                let Some(location) = response
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                else {
                    return AttemptOutcome::FailFast(InstallerError::new(
                        "redirect_rejected",
                        format!(
                            "{}: redirect missing Location header",
                            sanitize_url_for_error(&current_url)
                        ),
                    ));
                };
                current_url = match resolve_and_validate_redirect(&current_url, location) {
                    Ok(next) => next,
                    Err(err) => return AttemptOutcome::FailFast(err),
                };
                hops += 1;
                continue;
            }
            break response;
        };

        let safe_url = sanitize_url_for_error(&current_url);
        let code = response.status().as_u16();
        if code < 400 {
            return AttemptOutcome::Ok(response);
        }

        let retry_after = header_retry_after(&response);
        classify_http_error_outcome(code, &safe_url, retry_after)
    }

    pub fn fetch_checksum(self, repo: &str, tag: &str, asset: &str) -> Result<String> {
        let addr = release_url(repo, tag, &format!("{asset}.sha256"));
        self.fetch_checksum_from_url(&addr, asset)
    }

    /// Fetches and validates a SHA-256 checksum sidecar from `addr` with strict byte-limit
    /// enforcement ([`MAX_CHECKSUM_BYTES`]).
    pub fn fetch_checksum_from_url(self, addr: &str, asset: &str) -> Result<String> {
        let safe_addr = sanitize_url_for_error(addr);
        let mut response = self.get(addr, true, false)?;
        if let Some(len) = header_content_length(&response)
            && !check_response_byte_limit(len, MAX_CHECKSUM_BYTES)
        {
            return Err(InstallerError::new(
                "response_too_large",
                format!("{safe_addr}: checksum response exceeded {MAX_CHECKSUM_BYTES} bytes"),
            ));
        }
        let mut reader = response.body_mut().as_reader();
        let bytes = read_bounded_bytes(&mut reader, MAX_CHECKSUM_BYTES, &safe_addr)?;
        let body = String::from_utf8(bytes).map_err(|_| {
            InstallerError::new("checksum", format!("invalid SHA-256 checksum for {asset}"))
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

    pub fn fetch_releases_api(self, repo: &str) -> Option<Vec<Json>> {
        let api = api_base();
        let addr = format!("{api}/repos/{repo}/releases?per_page=100");
        let mut response = self.get(&addr, true, false).ok()?;
        if let Some(len) = header_content_length(&response)
            && !check_response_byte_limit(len, MAX_API_RESPONSE_BYTES)
        {
            return None;
        }
        let mut reader = response.body_mut().as_reader();
        let bytes = read_bounded_bytes(
            &mut reader,
            MAX_API_RESPONSE_BYTES,
            &sanitize_url_for_error(&addr),
        )
        .ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub fn fetch_latest_tag(self, repo: &str) -> Result<String> {
        let addr = format!("{}/{repo}/releases/latest", github_base());
        let response = self.get(&addr, false, false)?;
        let location = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                InstallerError::new(
                    "not_found",
                    format!(
                        "{}: no release found (HTTP {})",
                        sanitize_url_for_error(&addr),
                        response.status().as_u16()
                    ),
                )
            })?;
        let validated = resolve_and_validate_redirect(&addr, location)?;
        validated
            .rsplit_once("/releases/tag/")
            .map(|(_, tag)| tag.to_owned())
            .filter(|t| safe_tag(t))
            .ok_or_else(|| {
                InstallerError::new(
                    "not_found",
                    format!(
                        "{}: no release found (HTTP {})",
                        sanitize_url_for_error(&addr),
                        response.status().as_u16()
                    ),
                )
            })
    }

    pub fn discover_releases(self) -> Result<DiscoveredReleases> {
        let wants_pkg_repo = ui_asset().is_some_and(|(asset, _)| is_desktop_package(asset));
        let (cli_list, cli_latest, pkg_list, ui_list, ui_latest, srv_list, srv_latest) =
            thread::scope(|s| {
                let cli_api = s.spawn(|| self.fetch_releases_api(CLI_REPO));
                let cli_lat = s.spawn(|| self.fetch_latest_tag(CLI_REPO));
                let pkg_api = s.spawn(|| {
                    wants_pkg_repo
                        .then(|| self.fetch_releases_api(PACKAGES_REPO))
                        .flatten()
                });
                let ui_api = s.spawn(|| ui_asset().and_then(|_| self.fetch_releases_api(UI_REPO)));
                let ui_lat = s.spawn(|| ui_asset().map(|_| self.fetch_latest_tag(UI_REPO)));
                let srv_api = s.spawn(|| self.fetch_releases_api(SERVER_REPO));
                let srv_lat = s.spawn(|| self.fetch_latest_tag(SERVER_REPO));
                (
                    cli_api.join().unwrap(),
                    cli_lat.join().unwrap(),
                    pkg_api.join().unwrap(),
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
            && pkg_list.is_none()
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
        {
            hexu = Some(ReleaseTarget {
                repo: CLI_REPO.to_owned(),
                tag: tag.to_owned(),
                asset: cli_name.clone(),
            });
        }

        let pkg_list = pkg_list.unwrap_or_default();
        let ui_list = ui_list.unwrap_or_default();
        let mut ui =
            ui_asset().and_then(|(asset, _)| select_ui_from_lists(&pkg_list, &ui_list, asset));
        if ui.is_none()
            && let Some((asset, _)) = ui_asset()
            && let Some(tag) = ui_latest.as_deref()
        {
            ui = resolve_ui_latest_fallback(asset, tag, |repo, tag, asset| {
                self.optional_checksum(repo, tag, asset)
            })?;
        }

        let srv_list = srv_list.unwrap_or_default();
        let daemon_candidates = daemon_asset_candidates();
        let mut daemon = select_daemon_from_list(&srv_list, &daemon_candidates);

        if daemon.is_none()
            && let Some(tag) = srv_latest
                .as_deref()
                .filter(|t| ReleaseComponent::Server.matches_tag(t))
        {
            for asset in &daemon_candidates {
                if self.optional_checksum(SERVER_REPO, tag, asset)?.is_some() {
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

    #[allow(clippy::too_many_arguments)]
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
        self.retry_download(
            &addr,
            asset,
            expected_sha256,
            dest,
            MAX_DOWNLOAD_BYTES,
            cancelled,
            &mut on_progress,
        )
    }

    /// Downloads and verifies `addr` into `dest`, enforcing an explicit `max_bytes` upper bound.
    #[allow(clippy::too_many_arguments)]
    pub fn download_url_verified_with_limit(
        self,
        addr: &str,
        asset: &str,
        expected_sha256: &str,
        dest: &Path,
        max_bytes: u64,
        cancelled: &AtomicBool,
        mut on_progress: impl FnMut(DownloadProgress),
    ) -> Result {
        self.retry_download(
            addr,
            asset,
            expected_sha256,
            dest,
            max_bytes,
            cancelled,
            &mut on_progress,
        )
    }

    #[cfg(test)]
    fn download_from(self, addr: &str, asset: &str, expected_sha256: &str, dest: &Path) -> Result {
        let cancelled = AtomicBool::new(false);
        self.retry_download(
            addr,
            asset,
            expected_sha256,
            dest,
            MAX_DOWNLOAD_BYTES,
            &cancelled,
            &mut |_| {},
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn retry_download(
        self,
        addr: &str,
        asset: &str,
        expected_sha256: &str,
        dest: &Path,
        max_bytes: u64,
        cancelled: &AtomicBool,
        on_progress: &mut impl FnMut(DownloadProgress),
    ) -> Result {
        let mut retry = RetryState::new(HTTP_RETRY_BACKOFF, seed_from_str(addr));
        loop {
            match self.receive(
                addr,
                asset,
                expected_sha256,
                dest,
                max_bytes,
                cancelled,
                on_progress,
            ) {
                AttemptOutcome::Ok(()) => return Ok(()),
                AttemptOutcome::FailFast(err) => return Err(err),
                AttemptOutcome::Retryable { error, retry_after } => {
                    let Some(backoff_delay) = retry.next_delay() else {
                        return Err(error);
                    };
                    if cancelled.load(Ordering::Relaxed) {
                        return Err(InstallerError::cancelled());
                    }
                    match fs::remove_file(dest) {
                        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
                        _ => {}
                    }
                    let delay =
                        clamp_retry_delay(backoff_delay, retry_after, HTTP_RETRY_BACKOFF.max_delay);
                    thread::sleep(delay);
                    if cancelled.load(Ordering::Relaxed) {
                        return Err(InstallerError::cancelled());
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn receive(
        self,
        addr: &str,
        asset: &str,
        expected_sha256: &str,
        dest: &Path,
        max_bytes: u64,
        cancelled: &AtomicBool,
        on_progress: &mut impl FnMut(DownloadProgress),
    ) -> AttemptOutcome<(), InstallerError> {
        if cancelled.load(Ordering::Relaxed) {
            return AttemptOutcome::FailFast(InstallerError::cancelled());
        }
        // `self.get` already ran its bounded retry schedule (and fails fast on 400/401/403/404,
        // rejected redirects, TLS errors, and connection refused). Do not multiply retries.
        let mut response = match self.get(addr, true, true) {
            Ok(resp) => resp,
            Err(err) => return AttemptOutcome::FailFast(err),
        };
        let content_length = header_content_length(&response);
        if let Some(len) = content_length
            && !check_response_byte_limit(len, max_bytes)
        {
            return AttemptOutcome::FailFast(InstallerError::new(
                "response_too_large",
                format!("{asset}: download exceeded maximum size of {max_bytes} bytes"),
            ));
        }
        let total = content_length.filter(|&n| n > 0);
        let mut reader = response.body_mut().as_reader();
        let mut file = match fs::File::create_new(dest) {
            Ok(f) => f,
            Err(err) => return AttemptOutcome::FailFast(err.into()),
        };

        let outcome = (|| -> AttemptOutcome<(), InstallerError> {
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
                    return AttemptOutcome::FailFast(InstallerError::cancelled());
                }
                let n = match reader.read(&mut buf) {
                    Ok(n) => n,
                    Err(err) => {
                        let retryable = classify_io_error_kind(err.kind()) == RetryClass::Retryable;
                        let installer_err = if err.kind() == io::ErrorKind::TimedOut {
                            InstallerError::new("timeout", format!("{asset}: download timed out"))
                                .hint("check your connection and retry")
                        } else {
                            InstallerError::new(
                                "unavailable",
                                format!("{asset}: connection dropped"),
                            )
                            .hint("check your connection and retry")
                        };
                        return if retryable {
                            AttemptOutcome::Retryable {
                                error: installer_err,
                                retry_after: None,
                            }
                        } else {
                            AttemptOutcome::FailFast(installer_err)
                        };
                    }
                };
                if n == 0 {
                    break;
                }
                let next = downloaded.saturating_add(n as u64);
                if !check_response_byte_limit(next, max_bytes) {
                    return AttemptOutcome::FailFast(InstallerError::new(
                        "response_too_large",
                        format!("{asset}: download exceeded maximum size of {max_bytes} bytes"),
                    ));
                }
                hasher.update(&buf[..n]);
                if let Err(err) = file.write_all(&buf[..n]) {
                    return AttemptOutcome::FailFast(err.into());
                }
                downloaded = next;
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
                return AttemptOutcome::FailFast(InstallerError::cancelled());
            }

            let actual = format!("{:x}", hasher.finalize());
            if actual != expected_sha256 {
                return AttemptOutcome::Retryable {
                    error: InstallerError::new(
                        "checksum",
                        format!("SHA-256 checksum mismatch for {asset}"),
                    )
                    .hint(
                        "the download may be corrupted or tampered with; retry to download again",
                    ),
                    retry_after: None,
                };
            }

            if let Err(err) = file.sync_all() {
                return AttemptOutcome::FailFast(err.into());
            }
            if let Err(err) = fs_ops::set_mode(dest, 0o755) {
                return AttemptOutcome::FailFast(err.into());
            }
            AttemptOutcome::Ok(())
        })();

        if !matches!(outcome, AttemptOutcome::Ok(())) {
            drop(file);
            let _ = fs::remove_file(dest);
        }
        outcome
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

    #[test]
    fn desktop_package_inventory_matches_updates_selection_v1() {
        assert!(is_desktop_package("hexu-ui-linux-x64.AppImage"));
        assert!(is_desktop_package("hexu-ui-linux-x64.flatpak"));
        assert!(is_desktop_package("hexu-ui-macos.dmg"));

        assert!(!is_desktop_package("hexu-ui-linux-x64"));
        assert!(!is_desktop_package("hexu-ui-windows-x64.exe"));
        assert!(!is_desktop_package("hexu-ui-macos.dmg.sha256"));
        assert!(!is_desktop_package("hexu-ui-linux-x64.AppImage.sha256"));
        assert!(!is_desktop_package("hexu-linux-x64"));
    }

    #[test]
    fn packages_tags_and_u64_overflow_rejection() {
        assert!(is_packages_tag("hexu-packages-v1.1.18"));
        assert!(is_packages_tag("hexu-packages-v1.1.18-2"));
        assert!(!is_packages_tag("hexu-packages-v1.1.18-0"));
        assert!(!is_packages_tag("hexu-packages-v1.1.18-01"));
        assert!(!is_packages_tag("hexu-ui-v1.1.18"));

        // u64::MAX is accepted; u64::MAX + 1 is rejected instead of silently dropped.
        assert!(is_valid_release_tag("hexu-ui-v18446744073709551615.0.0"));
        assert!(!is_valid_release_tag("hexu-ui-v18446744073709551616.0.0"));
        assert!(!is_valid_release_tag("hexu-ui-v999999999999999999999.1.0"));
        assert!(!is_valid_release_tag("hexu-ui-v"));
        assert!(is_canonical_component_tag("hexu-packages-v1.2.3"));
        assert!(is_canonical_component_tag("hexu-installer-v1.0.6"));
        assert!(!is_canonical_component_tag("v1.2.3"));
        assert_eq!(
            compare_release_rank("hexu-ui-v18446744073709551615.0.0", "hexu-ui-v1.2.3"),
            Some(CmpOrdering::Greater)
        );
        assert_eq!(
            compare_release_rank("hexu-ui-v18446744073709551616.0.0", "hexu-ui-v1.2.3"),
            None
        );
        assert_eq!(
            compare_release_rank("hexu-packages-v1.2.3", "v99.0.0"),
            Some(CmpOrdering::Greater)
        );
        assert_eq!(
            compare_release_tags("hexu-ui-v01.2.3", "hexu-ui-v1.2.3"),
            Some(CmpOrdering::Greater)
        );

        let list = json!([
            {"tag_name": "hexu-ui-v18446744073709551616.9.9", "draft": false, "prerelease": false, "assets": [{"name": "hexu-ui-linux-x64"}]},
            {"tag_name": "hexu-ui-v18446744073709551615.0.0", "draft": false, "prerelease": false, "assets": [{"name": "hexu-ui-linux-x64"}]},
            {"tag_name": "hexu-ui-v1.2.3", "draft": false, "prerelease": false, "assets": [{"name": "hexu-ui-linux-x64"}]}
        ]);
        assert_eq!(
            select_from_list(list.as_array().unwrap(), "hexu-ui-linux-x64", "ui"),
            Some("hexu-ui-v18446744073709551615.0.0")
        );
    }

    #[test]
    fn all_five_component_tracks_and_any_select_through_updates_selection() {
        assert!(is_hexu_tag("hexu-v1.2.3-4"));
        assert!(is_ui_tag("hexu-ui-v1.2.3"));
        assert!(is_ui_tag("v0.23.0-hexu-1"));
        assert!(is_server_tag("hexu-server-v0.24.0-1"));
        assert!(is_server_tag("v0.23.0-hexu-1"));
        assert!(is_packages_tag("hexu-packages-v1.1.18"));
        assert!(is_installer_tag("hexu-installer-v1.0.6"));
        assert!(!is_installer_tag("v1.0.6"));

        let asset = "shared-bundle";
        let list = json!([
            {"tag_name": "hexu-v1.0.0-10", "draft": false, "prerelease": false, "assets": [{"name": asset}]},
            {"tag_name": "hexu-v18446744073709551616.0.0", "draft": false, "prerelease": false, "assets": [{"name": asset}]},
            {"tag_name": "hexu-ui-v1.2.0", "draft": false, "prerelease": false, "assets": [{"name": asset}]},
            {"tag_name": "hexu-ui-v9.0.0", "draft": false, "prerelease": true, "assets": [{"name": asset}]},
            {"tag_name": "hexu-server-v0.24.0-2", "draft": false, "prerelease": false, "assets": [{"name": asset}]},
            {"tag_name": "hexu-packages-v1.1.18", "draft": false, "prerelease": false, "assets": [{"name": asset}]},
            {"tag_name": "hexu-installer-v1.0.6", "draft": false, "prerelease": false, "assets": [{"name": asset}]},
            {"tag_name": "hexu-installer-v1.0.7", "draft": true, "prerelease": false, "assets": [{"name": asset}]},
            {"tag_name": "v99.0.0-hexu-1", "draft": false, "prerelease": false, "assets": [{"name": asset}]},
            {"tag_name": "../hexu-v99.0.0", "draft": false, "prerelease": false, "assets": [{"name": asset}]}
        ]);
        let entries = list.as_array().unwrap();

        assert_eq!(
            select_from_list(entries, asset, "hexu"),
            Some("hexu-v1.0.0-10")
        );
        assert_eq!(
            select_from_list(entries, asset, "cli"),
            Some("hexu-v1.0.0-10")
        );
        assert_eq!(
            select_from_list(entries, asset, "ui"),
            Some("hexu-ui-v1.2.0")
        );
        assert_eq!(
            select_from_list(entries, asset, "server"),
            Some("hexu-server-v0.24.0-2")
        );
        assert_eq!(
            select_from_list(entries, asset, "daemon"),
            Some("hexu-server-v0.24.0-2")
        );
        assert_eq!(
            select_from_list(entries, asset, "packages"),
            Some("hexu-packages-v1.1.18")
        );
        assert_eq!(
            select_from_list(entries, asset, "installer"),
            Some("hexu-installer-v1.0.6")
        );
        // `Any` accepts every safe canonical component track and outranks legacy `v99.0.0-hexu-1`.
        assert_eq!(
            select_from_list(entries, asset, "any"),
            Some("hexu-ui-v1.2.0")
        );
    }

    #[test]
    fn equal_rank_tie_breaking_is_feed_order_independent() {
        let a_first = json!([
            {"tag_name": "hexu-ui-v01.0.0", "draft": false, "prerelease": false, "assets": [{"name": "hexu-ui-linux-x64"}]},
            {"tag_name": "hexu-ui-v1.0.0", "draft": false, "prerelease": false, "assets": [{"name": "hexu-ui-linux-x64"}]}
        ]);
        let b_first = json!([
            {"tag_name": "hexu-ui-v1.0.0", "draft": false, "prerelease": false, "assets": [{"name": "hexu-ui-linux-x64"}]},
            {"tag_name": "hexu-ui-v01.0.0", "draft": false, "prerelease": false, "assets": [{"name": "hexu-ui-linux-x64"}]}
        ]);
        assert_eq!(
            select_from_list(a_first.as_array().unwrap(), "hexu-ui-linux-x64", "ui"),
            Some("hexu-ui-v01.0.0")
        );
        assert_eq!(
            select_from_list(b_first.as_array().unwrap(), "hexu-ui-linux-x64", "ui"),
            Some("hexu-ui-v01.0.0")
        );

        let candidates = vec!["hexu-server-linux-x64".to_owned()];
        let srv_a_first = json!([
            {"tag_name": "hexu-server-v01.2.0", "draft": false, "prerelease": false, "assets": [{"name": "hexu-server-linux-x64"}]},
            {"tag_name": "hexu-server-v1.2.0", "draft": false, "prerelease": false, "assets": [{"name": "hexu-server-linux-x64"}]}
        ]);
        let srv_b_first = json!([
            {"tag_name": "hexu-server-v1.2.0", "draft": false, "prerelease": false, "assets": [{"name": "hexu-server-linux-x64"}]},
            {"tag_name": "hexu-server-v01.2.0", "draft": false, "prerelease": false, "assets": [{"name": "hexu-server-linux-x64"}]}
        ]);
        assert_eq!(
            select_daemon_from_list(srv_a_first.as_array().unwrap(), &candidates).map(|t| t.tag),
            Some("hexu-server-v01.2.0".to_owned())
        );
        assert_eq!(
            select_daemon_from_list(srv_b_first.as_array().unwrap(), &candidates).map(|t| t.tag),
            Some("hexu-server-v01.2.0".to_owned())
        );
    }

    #[test]
    fn desktop_packages_prefer_packages_repo_without_shadowing_newer_ui_repo() {
        let pkg = json!([
            {"tag_name": "hexu-packages-v1.1.18", "draft": false, "prerelease": false, "assets": [{"name": "hexu-ui-macos.dmg"}]}
        ]);
        let ui_equal = json!([
            {"tag_name": "hexu-ui-v1.1.18", "draft": false, "prerelease": false, "assets": [{"name": "hexu-ui-macos.dmg"}]}
        ]);
        let ui_newer = json!([
            {"tag_name": "hexu-ui-v1.1.19", "draft": false, "prerelease": false, "assets": [{"name": "hexu-ui-macos.dmg"}]}
        ]);
        let ui_legacy = json!([
            {"tag_name": "v99.0.0-hexu-1", "draft": false, "prerelease": false, "assets": [{"name": "hexu-ui-macos.dmg"}]}
        ]);

        // Equal version prefers PACKAGES_REPO.
        assert_eq!(
            select_ui_from_lists(
                pkg.as_array().unwrap(),
                ui_equal.as_array().unwrap(),
                "hexu-ui-macos.dmg"
            ),
            Some(ReleaseTarget {
                repo: PACKAGES_REPO.to_owned(),
                tag: "hexu-packages-v1.1.18".to_owned(),
                asset: "hexu-ui-macos.dmg".to_owned(),
            })
        );

        // Newer UI_REPO release is not shadowed by older PACKAGES_REPO.
        assert_eq!(
            select_ui_from_lists(
                pkg.as_array().unwrap(),
                ui_newer.as_array().unwrap(),
                "hexu-ui-macos.dmg"
            ),
            Some(ReleaseTarget {
                repo: UI_REPO.to_owned(),
                tag: "hexu-ui-v1.1.19".to_owned(),
                asset: "hexu-ui-macos.dmg".to_owned(),
            })
        );

        // Canonical PACKAGES_REPO beats legacy v* UI_REPO tag.
        assert_eq!(
            select_ui_from_lists(
                pkg.as_array().unwrap(),
                ui_legacy.as_array().unwrap(),
                "hexu-ui-macos.dmg"
            ),
            Some(ReleaseTarget {
                repo: PACKAGES_REPO.to_owned(),
                tag: "hexu-packages-v1.1.18".to_owned(),
                asset: "hexu-ui-macos.dmg".to_owned(),
            })
        );

        // Non-desktop-package binary ignores PACKAGES_REPO completely.
        let pkg_non_desktop = json!([
            {"tag_name": "hexu-packages-v9.9.9", "draft": false, "prerelease": false, "assets": [{"name": "hexu-ui-linux-x64"}]}
        ]);
        let ui_bin = json!([
            {"tag_name": "hexu-ui-v1.1.18", "draft": false, "prerelease": false, "assets": [{"name": "hexu-ui-linux-x64"}]}
        ]);
        assert_eq!(
            select_ui_from_lists(
                pkg_non_desktop.as_array().unwrap(),
                ui_bin.as_array().unwrap(),
                "hexu-ui-linux-x64"
            ),
            Some(ReleaseTarget {
                repo: UI_REPO.to_owned(),
                tag: "hexu-ui-v1.1.18".to_owned(),
                asset: "hexu-ui-linux-x64".to_owned(),
            })
        );
    }

    #[test]
    fn latest_fallback_routes_desktop_packages_and_surfaces_transient_errors() {
        // 1. Found in PACKAGES_REPO -> UseResult (no UI_REPO probe).
        let mut probed = Vec::new();
        let target =
            resolve_ui_latest_fallback("hexu-ui-macos.dmg", "hexu-ui-v1.1.18", |repo, tag, _| {
                probed.push((repo.to_owned(), tag.to_owned()));
                Ok(Some("a".repeat(64)))
            })
            .unwrap();
        assert_eq!(
            probed,
            vec![(PACKAGES_REPO.to_owned(), "hexu-packages-v1.1.18".to_owned())]
        );
        assert_eq!(
            target,
            Some(ReleaseTarget {
                repo: PACKAGES_REPO.to_owned(),
                tag: "hexu-packages-v1.1.18".to_owned(),
                asset: "hexu-ui-macos.dmg".to_owned(),
            })
        );

        // 2. NotFound in PACKAGES_REPO -> FallbackLegacyUi.
        let mut probed = Vec::new();
        let target =
            resolve_ui_latest_fallback("hexu-ui-macos.dmg", "hexu-ui-v1.1.17", |repo, tag, _| {
                probed.push((repo.to_owned(), tag.to_owned()));
                Ok((repo == UI_REPO).then(|| "b".repeat(64)))
            })
            .unwrap();
        assert_eq!(
            probed,
            vec![
                (PACKAGES_REPO.to_owned(), "hexu-packages-v1.1.17".to_owned()),
                (UI_REPO.to_owned(), "hexu-ui-v1.1.17".to_owned()),
            ]
        );
        assert_eq!(
            target,
            Some(ReleaseTarget {
                repo: UI_REPO.to_owned(),
                tag: "hexu-ui-v1.1.17".to_owned(),
                asset: "hexu-ui-macos.dmg".to_owned(),
            })
        );

        // 3. Transient/integrity error in PACKAGES_REPO -> SurfaceError (NO fallback to UI_REPO).
        let mut probed = Vec::new();
        let err =
            resolve_ui_latest_fallback("hexu-ui-macos.dmg", "hexu-ui-v1.1.18", |repo, tag, _| {
                probed.push((repo.to_owned(), tag.to_owned()));
                Err(InstallerError::new("unavailable", "HTTP 503"))
            })
            .unwrap_err();
        assert_eq!(err.kind, "unavailable");
        assert_eq!(
            probed,
            vec![(PACKAGES_REPO.to_owned(), "hexu-packages-v1.1.18".to_owned())]
        );

        // 4. Legacy v* tag skips PACKAGES_REPO directly.
        let mut probed = Vec::new();
        let target =
            resolve_ui_latest_fallback("hexu-ui-macos.dmg", "v0.23.0-hexu-12", |repo, tag, _| {
                probed.push((repo.to_owned(), tag.to_owned()));
                Ok(Some("c".repeat(64)))
            })
            .unwrap();
        assert_eq!(
            probed,
            vec![(UI_REPO.to_owned(), "v0.23.0-hexu-12".to_owned())]
        );
        assert_eq!(
            target,
            Some(ReleaseTarget {
                repo: UI_REPO.to_owned(),
                tag: "v0.23.0-hexu-12".to_owned(),
                asset: "hexu-ui-macos.dmg".to_owned(),
            })
        );
    }

    #[test]
    fn http_error_outcome_and_retry_schedule_match_core_network_policy() {
        let defaults = BackoffPolicy::default();
        assert_eq!(HTTP_RETRY_BACKOFF.initial_delay, defaults.initial_delay);
        assert_eq!(HTTP_RETRY_BACKOFF.max_delay, defaults.max_delay);
        assert_eq!(
            HTTP_RETRY_BACKOFF.jitter_ratio_bps,
            defaults.jitter_ratio_bps
        );
        assert_eq!(HTTP_RETRY_BACKOFF.max_attempts, Some(ATTEMPTS));
        assert_eq!(MAX_RETRY_AFTER_DELAY, defaults.max_delay);

        let url = "https://github.com/hexuai/hexu/releases/download/hexu-v1.0.0/hexu";
        let ra = Some(Duration::from_secs(7));
        for (code, expected_kind, expected_retryable) in [
            (400u16, "bad_request", false),
            (401, "unauthorized", false),
            (403, "forbidden", false),
            (404, "not_found", false),
            (405, "client_error", false),
            (408, "unavailable", true),
            (429, "unavailable", true),
            (500, "unavailable", true),
            (503, "unavailable", true),
            (599, "unavailable", true),
            (600, "client_error", false),
        ] {
            let expected_core = code <= 599
                && net_policy::is_retryable_error_kind(net_policy::ERROR_KIND_HTTP, code);
            assert_eq!(expected_core, expected_retryable, "status={code}");
            match classify_http_error_outcome::<()>(code, url, ra) {
                AttemptOutcome::Retryable { error, retry_after } => {
                    assert!(expected_retryable, "status={code} unexpectedly retryable");
                    assert_eq!(error.kind, expected_kind, "status={code}");
                    assert_eq!(retry_after, ra, "status={code}");
                }
                AttemptOutcome::FailFast(error) => {
                    assert!(!expected_retryable, "status={code} unexpectedly fail-fast");
                    assert_eq!(error.kind, expected_kind, "status={code}");
                }
                AttemptOutcome::Ok(()) => unreachable!(),
            }
        }

        // `clamp_retry_delay` matches `hexu_network::policy::effective_floor_ns` across bounds.
        assert_eq!(
            clamp_retry_delay(Duration::ZERO, None, Duration::ZERO),
            MIN_BACKOFF_DELAY
        );
        assert_eq!(
            clamp_retry_delay(
                Duration::from_millis(250),
                Some(Duration::from_secs(5)),
                Duration::from_secs(30)
            ),
            Duration::from_secs(5)
        );
        assert_eq!(
            clamp_retry_delay(
                Duration::from_secs(40),
                Some(Duration::from_secs(90)),
                Duration::from_secs(30)
            ),
            Duration::from_secs(30)
        );
        assert_eq!(
            clamp_retry_delay(
                Duration::from_millis(400),
                Some(Duration::from_millis(100)),
                Duration::from_secs(30)
            ),
            Duration::from_millis(400)
        );
    }
}
