#![forbid(unsafe_code)]
//! Wave 5 redaction & control-character isolation invariants for `hexu-installer` (`--locked`).
//!
//! Feeds a comprehensive 32-pattern synthetic secret-canary corpus (AWS `AKIA`/`ASIA`,
//! GitHub `ghp_`/`github_pat_`, GitLab `glpat-`, Slack `xoxb-`/`xoxp-`, Stripe
//! `sk_live_`/`rk_live_`, OpenAI/Anthropic `sk-`, JWT `eyJ`, `Bearer`/`Basic`, URL
//! `user:pass@host`, `?token=`, `#offer=`, PEM private keys, `Cookie: session=`,
//! 32-char hex/base64, plus BiDi/CRLF/C0/DEL/C1-wrapped variants) into every
//! consumer-visible redacted summary, diagnostic, and error surface in
//! `hexu-installer` (`redact_secrets`, `sanitize_url_for_error`, `has_secret_pattern`,
//! `InstallerError`, redirect/archive/path validators, CLI binary error output) and
//! all locked `hexu-*` dependencies (`hexu-home-api`, `hexu-paseo-home-plugin`,
//! `hexu-network`, `hexu-plugin-api`, `hexu-updates-selection-*`,
//! `hexu-updates-replacement-*`), asserting:
//! - ZERO exact, lowercase, or percent-encoded substring leakage,
//! - ZERO raw C0/DEL/C1/BiDi control characters surviving into `Display`, `Debug`,
//!   `{:#?}`, and `std::error::Error::source()` chains.

use hexu_home_api::{
    ConflictProbe, HexuHomeEnv, HexuHomeSource, HomeEnvDiagnostic, HomeEnvError, HomeEnvErrorKind,
    HomeEnvVar, HomePlatform, HomeProbe, HomeResolution, HomeResolutionDiagnostic,
    REDACTED_HOME_VALUE, SanitizedHomeEnv, resolve_home_env,
};
use hexu_installer::{
    Args, Component, ProgressEvent, StepStatus,
    backoff::seed_from_str,
    fs_ops::{
        InstallerError, REDACTED as INSTALLER_REDACTED, ensure_within_root, has_secret_pattern,
        redact_secrets, sanitize_url_for_error, validate_archive_entry_path,
    },
    init_core_services,
    net::{
        PACKAGES_REPO, RedirectRejectReason, parse_retry_after_at, resolve_and_validate_redirect,
        resolve_ui_latest_fallback, select_daemon_from_list, select_from_list,
        select_ui_from_lists, validate_redirect_target,
    },
};
use hexu_network::{
    BackoffPolicy, BurstPacerConfig, ConnectBurstPacer, FAIR_TARGET_SLOTS, PaceDecision,
    PacerSnapshot, RetryError, RetryState, retry_with_backoff,
};
use hexu_paseo_home_plugin::paths;
use hexu_plugin_api::{
    REDACTED as PLUGIN_REDACTED,
    adapters::{self, ManifestError},
    host::{
        Catalog, Context, Contract, ContractDiagnostic, ContractDisposition, Exports, HostError,
        HostErrorDiagnostic, Plugin,
    },
    is_valid_name,
    lifecycle::{Blocker, BlockerSummary},
    registry::{
        Deployment, Instance, LeaseError, LookupDisposition, Need, PlanError, Registry,
        ResolutionDiagnostic, StartError,
    },
};
use hexu_updates_replacement_api::{
    BackupCandidate, BackupSlot, DEFAULT_NUMBERED_SLOT_COUNT, RETRY_DEADLINE_MS, ReplacementEvent,
    ReplacementState, RetryDecision, SlotProbe, StepEffect, UpdatesReplacementService,
    WIN_ERROR_SHARING_VIOLATION,
    handover::{
        DurableCommitOutcome, DurableCommitReceipt, DurableOwnerObservation, DurableOwnerRecord,
        DurableOwnerResolution, DurableRecordStatus, FencedHandoverState, TaggedOwnerEvidence,
    },
};
use hexu_updates_replacement_plugin::{
    PosixRenameError, RenameFallbackAction, ReplacementDiagnostic, ReplacementPlatform,
    RollbackDisposition, StagingPathError, UpdatesReplacementPlugin, classify_posix_errno,
    classify_rollback_disposition, parse_backup_slot_name, plan_posix_rename_fallback,
    validate_staging_pair,
};
use hexu_updates_selection_api::{
    AssetLookupOutcome, NextAssetAction, PackageFeed, ReleaseCandidate, ReleaseChannel,
    ReleaseComponent, ReleaseSelectionSummary, TagInspection, TagRejectionReason,
    UpdatesSelectionService, inspect_candidate_for_component, inspect_tag_for_component,
    is_safe_tag, resolve_next_asset_action, select_component_release_with_summary,
    summarize_component_selection,
};
use hexu_updates_selection_plugin::UpdatesSelectionPlugin;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fmt,
    future::{Future, pending, ready},
    io,
    num::NonZeroU32,
    path::Path,
    pin::pin,
    process::{Command, Stdio},
    sync::Arc,
    task::{Context as TaskContext, Poll, Wake, Waker},
    time::Duration,
};

const INSTALLER_BIN: &str = env!("CARGO_BIN_EXE_hexu-installer");

#[derive(Clone, Copy)]
struct SecretCanary {
    id: &'static str,
    raw: &'static str,
    marker: &'static str,
    sub_markers: &'static [&'static str],
    direct_bare_redacted: bool,
}

/// 32-pattern synthetic secret-canary corpus covering major credential shapes
/// plus BiDi/CRLF/C0/DEL/C1 control-character wrappers.
const SECRET_CANARIES: [SecretCanary; 32] = [
    SecretCanary {
        id: "aws_akia",
        raw: "AKIAFIXTUREECA52",
        marker: "AKIAFIXTUREECA52",
        sub_markers: &["W5CANARY01SYNTH"],
        direct_bare_redacted: true,
    },
    SecretCanary {
        id: "aws_asia",
        raw: "ASIAFIXTURE02FEA",
        marker: "ASIAFIXTURE02FEA",
        sub_markers: &["W5CANARY02SYNTH"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "github_ghp",
        raw: "ghp_FIXTURE07E",
        marker: "W5Canary03SynthGitHubTok9a8b7c6d5e4f",
        sub_markers: &["ghp_W5Canary03"],
        direct_bare_redacted: true,
    },
    SecretCanary {
        id: "github_pat",
        raw: "github_pat_FIXTUREAEF",
        marker: "11W5CANARY04SYNTH_9f8e7d6c5b4a3210fedc",
        sub_markers: &["github_pat_11W5CANARY04"],
        direct_bare_redacted: true,
    },
    SecretCanary {
        id: "gitlab_glpat",
        raw: "glpat-FIXTURED6E0",
        marker: "W5Canary05SynthGitLab9x8y7z6w",
        sub_markers: &["glpat-W5Canary05"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "slack_xoxb",
        raw: "xoxb-FIXTURECA1",
        marker: "W5Canary06SlackBot",
        sub_markers: &["xoxb-FIXTURE78F"],
        direct_bare_redacted: true,
    },
    SecretCanary {
        id: "slack_xoxp",
        raw: "xoxp-FIXTURE52C",
        marker: "W5Canary07SlackUsr",
        sub_markers: &["xoxp-FIXTURE4BE"],
        direct_bare_redacted: true,
    },
    SecretCanary {
        id: "stripe_sk_live",
        raw: "sk_live_FIXTUREF26",
        marker: "51W5Canary08StripeSecret9a8b7c6d",
        sub_markers: &["sk_live_FIXTUREAEA"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "stripe_rk_live",
        raw: "rk_live_FIXTURE1EB",
        marker: "51W5Canary09StripeRestr4e3d2c1b",
        sub_markers: &["rk_live_FIXTURE284"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "openai_sk",
        raw: "sk-proj-FIXTURECDC81",
        marker: "W5Canary10OpenAiKey7m6n5p4q3r2s",
        sub_markers: &["sk-proj-W5Canary10"],
        direct_bare_redacted: true,
    },
    SecretCanary {
        id: "anthropic_sk",
        raw: "sk-FIXTURE9254B",
        marker: "W5Canary11AnthropicKey8u7v6w5x",
        sub_markers: &["sk-FIXTUREA6DC7"],
        direct_bare_redacted: true,
    },
    SecretCanary {
        id: "jwt_rs256",
        raw: "eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ3NWNhbmFyeTEyIn0.W5Canary12JwtSig9z8y7x",
        marker: "W5Canary12JwtSig9z8y7x",
        sub_markers: &["eyJhbGciOiJSUzI1NiIs", "eyJzdWIiOiJ3NWNhbmFyeTEyIn0"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "bearer_auth",
        raw: "Bearer W5Canary13BearerTok9q8w7e6r5t",
        marker: "W5Canary13BearerTok9q8w7e6r5t",
        sub_markers: &["Bearer W5Canary13"],
        direct_bare_redacted: true,
    },
    SecretCanary {
        id: "basic_auth",
        raw: "Basic VzVDYW5hcnkxNDpTeW50aFBhc3MxNA==",
        marker: "VzVDYW5hcnkxNDpTeW50aFBhc3MxNA==",
        sub_markers: &["Basic VzVDYW5hcnkxND"],
        direct_bare_redacted: true,
    },
    SecretCanary {
        id: "url_userinfo",
        raw: "https://w5canary15u:W5Canary15Pass9x8y@vault15.example.invalid:8443/v1/feed",
        marker: "W5Canary15Pass9x8y",
        sub_markers: &["w5canary15u"],
        direct_bare_redacted: true,
    },
    SecretCanary {
        id: "url_query_token",
        raw: "https://feed16.example.invalid/v1/bin?token=W5Canary16QueryTok91a2b3",
        marker: "W5Canary16QueryTok91a2b3",
        sub_markers: &["?token=W5Canary16"],
        direct_bare_redacted: true,
    },
    SecretCanary {
        id: "url_query_api_key",
        raw: "https://feed17.example.invalid/v1/bin?api_key=W5Canary17ApiKey82d3e4&mode=direct",
        marker: "W5Canary17ApiKey82d3e4",
        sub_markers: &["?api_key=W5Canary17"],
        direct_bare_redacted: true,
    },
    SecretCanary {
        id: "url_fragment_offer",
        raw: "https://relay18.example.invalid/join#offer=W5Canary18OfferFrag73e4f5",
        marker: "W5Canary18OfferFrag73e4f5",
        sub_markers: &["#offer=W5Canary18"],
        direct_bare_redacted: true,
    },
    SecretCanary {
        id: "pem_pkcs8_private_key",
        raw: "-----BEGIN PRIVATE KEY-----\nsynthetic redaction fixture\n-----END PRIVATE KEY-----",
        marker: "MIIEW5Canary19SynthPemBody0123456789",
        sub_markers: &["BEGIN PRIVATE KEY", "END PRIVATE KEY"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "pem_ec_private_key",
        raw: "-----BEGIN EC PRIVATE KEY-----\nsynthetic redaction fixture\n-----END EC PRIVATE KEY-----",
        marker: "MHcCW5Canary20SynthEcPemBody98765432",
        sub_markers: &["BEGIN EC PRIVATE KEY", "END EC PRIVATE KEY"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "cookie_session",
        raw: "Cookie: session=W5Canary21SessionId64f5a6b7; HttpOnly",
        marker: "W5Canary21SessionId64f5a6b7",
        sub_markers: &["Cookie: session=W5Canary21"],
        direct_bare_redacted: true,
    },
    SecretCanary {
        id: "set_cookie_sid",
        raw: "Set-Cookie: sid=W5Canary22SetCookie3q2w1e0r; Secure",
        marker: "W5Canary22SetCookie3q2w1e0r",
        sub_markers: &["Set-Cookie: sid=W5Canary22"],
        direct_bare_redacted: true,
    },
    SecretCanary {
        id: "hex32_token",
        raw: "c4a9e1f20b7d83615e2a9c40d7b1e823",
        marker: "c4a9e1f20b7d83615e2a9c40d7b1e823",
        sub_markers: &["c4a9e1f20b7d8361"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "hex64_token",
        raw: "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b023de24",
        marker: "9f86d081884c7d659a2feaa0c55ad015",
        sub_markers: &["a3bf4f1b2b0b822cd15d6c15b023de24"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "base64_std32",
        raw: "Q2FuYXJ5MjVTeW50aEJhc2U2NFRva2VuOTg3NjU0==",
        marker: "Q2FuYXJ5MjVTeW50aEJhc2U2NFRva2VuOTg3NjU0==",
        sub_markers: &["Q2FuYXJ5MjVTeW50aEJhc2U2"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "base64url_44",
        raw: "Q2FuYXJ5MjZTeW50aFVybFNhZmVCYXNlNjRfOTg3NjU0",
        marker: "Q2FuYXJ5MjZTeW50aFVybFNhZmVCYXNlNjRfOTg3NjU0",
        sub_markers: &["Q2FuYXJ5MjZTeW50aFVybFNh"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "bidi_rlo_aws",
        raw: "\u{202E}AKIA9W5CANARY27BIDIRLO\u{202C}",
        marker: "AKIA9W5CANARY27BIDIRLO",
        sub_markers: &["W5CANARY27BIDIRLO"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "bidi_lri_github",
        raw: "\u{2066}ghp_FIXTURE33E\u{2069}",
        marker: "W5Canary28BidiIsolateTok",
        sub_markers: &["ghp_W5Canary28"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "bidi_alm_rlm_bearer",
        raw: "\u{061C}Bearer \u{200F}W5Canary29BidiAlmRlmTok\u{200E}",
        marker: "W5Canary29BidiAlmRlmTok",
        sub_markers: &["W5Canary29BidiAlmRlm"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "crlf_stripe",
        raw: "sk_live_FIXTURECEC\r\nX-Injected: W5Canary30CrlfPost",
        marker: "W5Canary30CrlfPre",
        sub_markers: &["W5Canary30CrlfPost", "X-Injected:"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "c0_nul_del_gitlab",
        raw: "\x00\x1b[31mglpat-FIXTUREB2E3\x07\x7f",
        marker: "W5Canary31NulAnsiDel",
        sub_markers: &["glpat-W5Canary31"],
        direct_bare_redacted: false,
    },
    SecretCanary {
        id: "c1_nel_csi_bidi_cookie",
        raw: "\u{0085}Cookie: session=\u{202B}W5Canary32C1BidiCookie\u{009B}31m\u{202C}",
        marker: "W5Canary32C1BidiCookie",
        sub_markers: &["Cookie: session="],
        direct_bare_redacted: false,
    },
];

#[inline]
fn is_forbidden_control_or_bidi(ch: char, allow_pretty_lf: bool) -> bool {
    let cp = ch as u32;
    if allow_pretty_lf && ch == '\n' {
        return false;
    }
    cp <= 0x1F
        || cp == 0x7F
        || (0x80..=0x9F).contains(&cp)
        || matches!(
            cp,
            0x061C | 0x200E | 0x200F | 0x2028..=0x202E | 0x2066..=0x2069
        )
}

fn percent_encode_component(raw: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(raw.len() * 3);
    for &b in raw.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn check_rendered_clean(
    surface: &str,
    rendered: &str,
    extra_needles: &[&str],
    allow_pretty_lf: bool,
) -> Result<(), String> {
    if let Some(ch) = rendered
        .chars()
        .find(|&c| is_forbidden_control_or_bidi(c, allow_pretty_lf))
    {
        return Err(format!(
            "{surface}: forbidden C0/DEL/C1/BiDi char U+{:04X} survived in {rendered:?}",
            ch as u32
        ));
    }

    let rendered_lower = rendered.to_lowercase();
    for canary in &SECRET_CANARIES {
        for needle in std::iter::once(canary.raw)
            .chain(std::iter::once(canary.marker))
            .chain(canary.sub_markers.iter().copied())
        {
            if needle.is_empty() {
                continue;
            }
            if rendered.contains(needle) {
                return Err(format!(
                    "{surface}: exact leak of canary '{}' ({needle:?}) in {rendered:?}",
                    canary.id
                ));
            }
            let needle_lower = needle.to_lowercase();
            if rendered_lower.contains(&needle_lower) {
                return Err(format!(
                    "{surface}: lowercase leak of canary '{}' ({needle_lower:?}) in {rendered:?}",
                    canary.id
                ));
            }
        }
    }

    for &needle in extra_needles {
        if needle.is_empty() {
            continue;
        }
        if rendered.contains(needle) {
            return Err(format!(
                "{surface}: exact leak of extra needle {needle:?} in {rendered:?}"
            ));
        }
        let needle_lower = needle.to_lowercase();
        if rendered_lower.contains(&needle_lower) {
            return Err(format!(
                "{surface}: lowercase leak of extra needle {needle_lower:?} in {rendered:?}"
            ));
        }
    }
    Ok(())
}

fn assert_rendered_clean(
    surface: &str,
    rendered: &str,
    extra_needles: &[&str],
    allow_pretty_lf: bool,
) {
    if let Err(msg) = check_rendered_clean(surface, rendered, extra_needles, allow_pretty_lf) {
        panic!("{msg}");
    }
}

fn assert_display_and_debug_clean<T: fmt::Display + fmt::Debug>(
    surface: &str,
    value: &T,
    extra_needles: &[&str],
) {
    assert_rendered_clean(
        &format!("{surface}::Display"),
        &value.to_string(),
        extra_needles,
        false,
    );
    assert_rendered_clean(
        &format!("{surface}::Debug"),
        &format!("{value:?}"),
        extra_needles,
        false,
    );
    assert_rendered_clean(
        &format!("{surface}::PrettyDebug"),
        &format!("{value:#?}"),
        extra_needles,
        true,
    );
}

fn assert_debug_only_clean<T: fmt::Debug>(surface: &str, value: &T, extra_needles: &[&str]) {
    assert_rendered_clean(
        &format!("{surface}::Debug"),
        &format!("{value:?}"),
        extra_needles,
        false,
    );
    assert_rendered_clean(
        &format!("{surface}::PrettyDebug"),
        &format!("{value:#?}"),
        extra_needles,
        true,
    );
}

fn assert_error_chain_clean(surface: &str, err: &(dyn Error + 'static), extra_needles: &[&str]) {
    let mut depth = 0usize;
    let mut current: Option<&dyn Error> = Some(err);
    while let Some(node) = current {
        let label = if depth == 0 {
            surface.to_owned()
        } else {
            format!("{surface}::source[{depth}]")
        };
        assert_rendered_clean(
            &format!("{label}::Display"),
            &node.to_string(),
            extra_needles,
            false,
        );
        assert_rendered_clean(
            &format!("{label}::Debug"),
            &format!("{node:?}"),
            extra_needles,
            false,
        );
        assert_rendered_clean(
            &format!("{label}::PrettyDebug"),
            &format!("{node:#?}"),
            extra_needles,
            true,
        );
        current = node.source();
        depth += 1;
    }
}

fn assert_installer_error_clean(surface: &str, err: &InstallerError, extra_needles: &[&str]) {
    assert_rendered_clean(
        &format!("{surface}::message"),
        &err.message,
        extra_needles,
        false,
    );
    if let Some(hint) = &err.hint {
        assert_rendered_clean(&format!("{surface}::hint"), hint, extra_needles, false);
    }
    let display = err.to_string();
    assert_rendered_clean(
        &format!("{surface}::Display"),
        &display,
        extra_needles,
        err.hint.is_some(),
    );
    assert_rendered_clean(
        &format!("{surface}::Debug"),
        &format!("{err:?}"),
        extra_needles,
        false,
    );
    assert_rendered_clean(
        &format!("{surface}::PrettyDebug"),
        &format!("{err:#?}"),
        extra_needles,
        true,
    );
}

fn valid_name_with_marker(prefix: &str, canary: &SecretCanary) -> String {
    let mut name = format!("{prefix}.");
    for ch in canary.marker.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
            name.push(ch);
        }
    }
    assert!(
        is_valid_name(&name),
        "valid_name_with_marker must satisfy is_valid_name: {name:?}"
    );
    name
}

fn v(version: u32) -> NonZeroU32 {
    NonZeroU32::new(version).expect("non-zero version")
}

struct NoopWake;

impl Wake for NoopWake {
    fn wake(self: Arc<Self>) {}
}

fn block_on_ready<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(NoopWake));
    let mut cx = TaskContext::from_waker(&waker);
    let mut fut = pin!(future);
    match fut.as_mut().poll(&mut cx) {
        Poll::Ready(val) => val,
        Poll::Pending => panic!("deterministic ready future returned Pending"),
    }
}

#[derive(Debug)]
struct InstallerErrorWrapper(InstallerError);

impl fmt::Display for InstallerErrorWrapper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "installer [{}]: {}", self.0.kind, self.0.message)
    }
}

impl Error for InstallerErrorWrapper {}

#[derive(Debug)]
struct RedactedSummaryCause<T: fmt::Display + fmt::Debug + 'static> {
    summary: T,
}

impl<T: fmt::Display + fmt::Debug + 'static> fmt::Display for RedactedSummaryCause<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "diagnostic cause: {}", self.summary)
    }
}

impl<T: fmt::Display + fmt::Debug + 'static> Error for RedactedSummaryCause<T> {}

#[derive(Debug)]
struct ChainedDiagnosticError<S: Error + 'static> {
    label: &'static str,
    source: S,
}

impl<S: Error + 'static> fmt::Display for ChainedDiagnosticError<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} failed: {}", self.label, self.source)
    }
}

impl<S: Error + 'static> Error for ChainedDiagnosticError<S> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.source)
    }
}

#[derive(Debug)]
struct RedactedNetworkCause {
    target_hash: u64,
    transient: bool,
}

impl fmt::Display for RedactedNetworkCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "redacted transport failure (target_hash={:#018x}, transient={})",
            self.target_hash, self.transient
        )
    }
}

impl Error for RedactedNetworkCause {}

#[derive(Debug)]
struct RedactedNetworkError {
    attempt: u32,
    cause: RedactedNetworkCause,
}

impl fmt::Display for RedactedNetworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "dial attempt {} failed (<redacted>)", self.attempt)
    }
}

impl Error for RedactedNetworkError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.cause)
    }
}

#[test]
fn canary_corpus_has_32_unique_patterns_and_detector_self_checks() {
    init_core_services();
    assert_eq!(SECRET_CANARIES.len(), 32);
    let ids: BTreeSet<&str> = SECRET_CANARIES.iter().map(|c| c.id).collect();
    let raws: BTreeSet<&str> = SECRET_CANARIES.iter().map(|c| c.raw).collect();
    let markers: BTreeSet<&str> = SECRET_CANARIES.iter().map(|c| c.marker).collect();
    assert_eq!(ids.len(), 32);
    assert_eq!(raws.len(), 32);
    assert_eq!(markers.len(), 32);

    for canary in &SECRET_CANARIES {
        assert!(canary.raw.contains(canary.marker));
        assert!(check_rendered_clean("self-raw", canary.raw, &[], false).is_err());
        assert!(
            check_rendered_clean("self-lower", &canary.marker.to_lowercase(), &[], false).is_err()
        );
    }

    for ch in [
        '\0', '\r', '\n', '\t', '\x07', '\x1b', '\x7f', '\u{0085}', '\u{009b}', '\u{061c}',
        '\u{200e}', '\u{200f}', '\u{2028}', '\u{2029}', '\u{202a}', '\u{202e}', '\u{2066}',
        '\u{2069}',
    ] {
        let sample = format!("safe-{ch}-tail");
        assert!(check_rendered_clean("ctrl-compact", &sample, &[], false).is_err());
        if ch != '\n' {
            assert!(check_rendered_clean("ctrl-pretty", &sample, &[], true).is_err());
        }
    }
}

#[test]
fn installer_redact_secrets_sanitize_url_and_error_cover_all_32_canaries() {
    init_core_services();

    for canary in &SECRET_CANARIES {
        let encoded = percent_encode_component(canary.raw);
        let extra = [encoded.as_str()];

        // 1. sanitize_url_for_error across all 5 supported URL schemes with BOTH raw canary
        //    query/fragment tails (including PEM newlines, CRLF, C0/DEL/C1/BiDi) and
        //    percent-encoded userinfo/query/fragment credentials.
        for scheme in ["https://", "http://", "socks5h://", "socks5://", "ftp://"] {
            let raw_tail_url = format!(
                "{scheme}objects.githubusercontent.com/hexuai/hexu/asset.bin?token={}#offer={}",
                canary.raw, canary.raw
            );
            let scrubbed_raw = sanitize_url_for_error(&raw_tail_url);
            assert_eq!(
                scrubbed_raw,
                format!("{scheme}objects.githubusercontent.com/hexuai/hexu/asset.bin")
            );
            assert_rendered_clean(
                "sanitize_url_for_error(raw_tail)",
                &scrubbed_raw,
                &extra,
                false,
            );

            let cred_url = format!(
                "{scheme}user:{encoded}@objects.githubusercontent.com/hexuai/hexu/asset.bin?token={encoded}#offer={encoded}"
            );
            assert!(has_secret_pattern(&cred_url));
            let scrubbed_cred = sanitize_url_for_error(&cred_url);
            assert_eq!(
                scrubbed_cred,
                format!("{scheme}objects.githubusercontent.com/hexuai/hexu/asset.bin")
            );
            assert_rendered_clean(
                "sanitize_url_for_error(userinfo_query_frag)",
                &scrubbed_cred,
                &extra,
                false,
            );
        }

        // 2. Direct bare detection for every directly matched pattern in redact_secrets.
        if canary.direct_bare_redacted {
            let bare_msg = format!("upstream rejected {}", canary.raw);
            assert!(
                has_secret_pattern(&bare_msg),
                "expected has_secret_pattern=true for bare canary {}",
                canary.id
            );
            let redacted = redact_secrets(&bare_msg);
            assert_rendered_clean("redact_secrets(bare)", &redacted, &extra, false);
            assert_eq!(
                redact_secrets(&redacted),
                redacted,
                "redact_secrets must be idempotent for {}",
                canary.id
            );
            assert!(!has_secret_pattern(&redacted));
        }

        // 3. Key-value, HTTP header, and URL diagnostic scrubbing for ALL 32 canaries.
        //    For single-line non-whitespace-delimited tokens (including raw BiDi/NUL/ESC/DEL/C1),
        //    feed the raw canary directly into `token=<raw>`; for multiline/whitespace-containing
        //    canaries, also feed each non-whitespace secret segment and the percent-encoded form.
        let has_ascii_delim = canary.raw.bytes().any(|b| {
            b.is_ascii_whitespace()
                || matches!(
                    b,
                    b'&' | b';' | b'"' | b'\'' | b',' | b')' | b']' | b'}' | b'<' | b'>'
                )
        });
        if !has_ascii_delim {
            let kv_raw = format!(
                "download failed token={} secret={} password={} api_key={}",
                canary.raw, canary.raw, canary.raw, canary.raw
            );
            assert!(has_secret_pattern(&kv_raw));
            let redacted_kv = redact_secrets(&kv_raw);
            assert!(redacted_kv.contains(INSTALLER_REDACTED));
            assert_rendered_clean("redact_secrets(raw_kv)", &redacted_kv, &extra, false);
            assert!(!has_secret_pattern(&redacted_kv));

            let auth_raw = format!(
                "Authorization: Bearer {} Proxy-Authorization: Basic {}",
                canary.raw, canary.raw
            );
            assert!(has_secret_pattern(&auth_raw));
            let redacted_auth = redact_secrets(&auth_raw);
            assert!(redacted_auth.contains(INSTALLER_REDACTED));
            assert_rendered_clean("redact_secrets(raw_auth)", &redacted_auth, &extra, false);
        }

        // Every single canary (including PEM, CRLF, Cookie, Bearer, Basic, C0/DEL/C1/BiDi)
        // embedded in URL + header + kv diagnostic payload:
        let diag_payload = format!(
            "GET https://u:{encoded}@objects.githubusercontent.com/bin?token={encoded}#offer={encoded} \
             Authorization: Bearer {encoded} X-API-Key: {encoded} Cookie: session={encoded} \
             client_secret={encoded} refresh_token={encoded} access_token={encoded} auth_token={encoded}"
        );
        assert!(has_secret_pattern(&diag_payload));
        let redacted_diag = redact_secrets(&diag_payload);
        assert!(redacted_diag.contains(INSTALLER_REDACTED));
        assert_rendered_clean("redact_secrets(composite)", &redacted_diag, &extra, false);
        assert_eq!(redact_secrets(&redacted_diag), redacted_diag);
        assert!(!has_secret_pattern(&redacted_diag));

        // 4. InstallerError::new + .hint() + From<io::Error> + Error::source() chain.
        let hint_payload = format!(
            "retry https://u:{encoded}@github.com/hexuai/hexu?token={encoded} with token={encoded}"
        );
        let err = InstallerError::new("download", &diag_payload).hint(&hint_payload);
        assert_installer_error_clean("InstallerError::new+hint", &err, &extra);

        let io_err = InstallerError::from(io::Error::new(
            io::ErrorKind::PermissionDenied,
            diag_payload.clone(),
        ));
        assert_installer_error_clean("InstallerError::from(io)", &io_err, &extra);

        let chained = ChainedDiagnosticError {
            label: "installer",
            source: InstallerErrorWrapper(err),
        };
        assert_error_chain_clean("ChainedDiagnosticError(installer)", &chained, &extra);

        // 5. seed_from_str & ProgressEvent / StepStatus / Component clean surfaces.
        let _ = seed_from_str(canary.raw);
        let _ = Component::ALL;
        let step_ev = ProgressEvent::Step {
            component: Component::Cli,
            status: StepStatus::Failed(redact_secrets(&diag_payload)),
        };
        assert_debug_only_clean("ProgressEvent(redacted)", &step_ev, &extra);
    }
}

#[test]
fn installer_redirect_archive_and_release_validators_never_leak_32_canaries() {
    init_core_services();
    let tmp = tempfile::tempdir().expect("tempdir");
    let gh_origin = "https://github.com/hexuai/hexu-cli/releases/download/hexu-v1.0.0/hexu";

    for (idx, canary) in SECRET_CANARIES.iter().enumerate() {
        let encoded = percent_encode_component(canary.raw);
        let extra = [encoded.as_str()];

        // 1. Redirect validation errors across all RedirectRejectReason categories.
        let bad_redirects = [
            format!("https://u:{encoded}@github.com/asset?token={encoded}"),
            format!("http://github.com/asset?token={encoded}"),
            format!("file:///etc/passwd?token={encoded}"),
            format!("https://evil-{idx}.example.invalid/{encoded}"),
            format!("https://github.com/a\r\n{}", canary.raw),
        ];
        for loc in &bad_redirects {
            let reason: RedirectRejectReason =
                validate_redirect_target(gh_origin, loc).unwrap_err();
            assert_debug_only_clean("RedirectRejectReason", &reason, &extra);
            let err: InstallerError = resolve_and_validate_redirect(gh_origin, loc).unwrap_err();
            assert_eq!(err.kind, "redirect_rejected");
            assert_installer_error_clean("resolve_and_validate_redirect(err)", &err, &extra);
        }

        // 2. Archive entry path and staging root confinement errors.
        for bad_path in [
            format!("../{}", canary.raw),
            format!("/etc/{}", canary.raw),
            format!("a\\{}", canary.raw),
            format!("C:{}\\payload", canary.raw),
        ] {
            let err = validate_archive_entry_path(Path::new(&bad_path)).unwrap_err();
            assert_eq!(err.kind, "path_escape");
            assert_installer_error_clean("validate_archive_entry_path(err)", &err, &extra);

            let root_err = ensure_within_root(tmp.path(), Path::new(&bad_path)).unwrap_err();
            assert_eq!(root_err.kind, "path_escape");
            assert_installer_error_clean("ensure_within_root(err)", &root_err, &extra);
        }

        // 3. Installer net helpers with canary-tainted release metadata & Retry-After.
        let _ = parse_retry_after_at(canary.raw, 1_709_208_000);
        let rel_list = vec![
            json!({
                "tag_name": canary.raw,
                "draft": false,
                "prerelease": false,
                "assets": [{ "name": "hexu-linux-x64" }],
            }),
            json!({
                "tag_name": "hexu-v1.4.0",
                "draft": false,
                "prerelease": false,
                "assets": [{ "name": "hexu-linux-x64" }],
            }),
        ];
        assert_eq!(
            select_from_list(&rel_list, "hexu-linux-x64", "cli"),
            Some("hexu-v1.4.0")
        );
        assert!(select_ui_from_lists(&rel_list, &rel_list, "hexu-ui-macos.dmg").is_none());
        assert!(
            select_daemon_from_list(&rel_list, &["hexu-server-linux-x64".to_owned()]).is_none()
        );
        let fb = resolve_ui_latest_fallback("hexu-ui-macos.dmg", canary.raw, |_, _, _| Ok(None))
            .expect("not-found or unsafe tag returns Ok(None)");
        assert!(fb.is_none());
        if !is_safe_tag(canary.raw) {
            let fb_unsafe =
                resolve_ui_latest_fallback("hexu-ui-macos.dmg", canary.raw, |_, _, _| {
                    panic!("unsafe tag must short-circuit before lookup")
                })
                .expect("unsafe tag short-circuits cleanly");
            assert!(fb_unsafe.is_none());
        }
        let fb_err = resolve_ui_latest_fallback(
            "hexu-ui-macos.dmg",
            "hexu-ui-v1.3.0",
            |_, _, _| {
                Err(InstallerError::new(
                    "checksum",
                    format!(
                        "mismatch for https://u:{encoded}@objects.githubusercontent.com/a?token={encoded}"
                    ),
                ))
            },
        )
        .unwrap_err();
        assert_eq!(fb_err.kind, "checksum");
        assert_installer_error_clean("resolve_ui_latest_fallback(err)", &fb_err, &extra);
        let _ = PACKAGES_REPO;

        // 4. Args::parse unknown-option error passes through InstallerError::new -> redact_secrets.
        let unknown_opt = format!(
            "--unknown=https://u:{encoded}@objects.githubusercontent.com/bin?token={encoded}#offer={encoded}"
        );
        let parse_err = Args::parse([unknown_opt.as_str()]).unwrap_err();
        assert_eq!(parse_err.kind, "usage");
        assert_installer_error_clean("Args::parse(unknown_opt)", &parse_err, &extra);
    }
}

#[test]
fn locked_hexu_network_home_plugin_and_update_surfaces_redact_all_32_canaries() {
    init_core_services();

    // 1. hexu-network: ConnectBurstPacer, PacerSnapshot, BurstPacerConfig, PaceDecision,
    //    BackoffPolicy, RetryState, RetryError, retry_with_backoff.
    let pacer_cfg = BurstPacerConfig::new(2, 20).with_jitter_bps(2_500);
    assert_debug_only_clean("BurstPacerConfig", &pacer_cfg, &[]);
    let mut pacer = ConnectBurstPacer::with_start_ms_and_seed(pacer_cfg, 1_000, 0x5610_CAFE_0001);
    let backoff_policy = BackoffPolicy {
        initial_delay: Duration::from_millis(10),
        max_delay: Duration::from_millis(80),
        max_attempts: Some(3),
        jitter_ratio_bps: 2_000,
    };
    assert_debug_only_clean("BackoffPolicy", &backoff_policy, &[]);

    for (idx, canary) in SECRET_CANARIES.iter().enumerate() {
        let now_ms = 1_000u64 + (idx as u64) * 125;
        let d_host: PaceDecision = pacer.try_acquire_host(now_ms, canary.raw);
        let target_hash = ConnectBurstPacer::hash_target(canary.raw);
        let d_for: PaceDecision = pacer.try_acquire_for(now_ms, target_hash);
        let snap: PacerSnapshot = pacer.snapshot(now_ms);
        assert_debug_only_clean("PaceDecision(host)", &d_host, &[]);
        assert_debug_only_clean("PaceDecision(for)", &d_for, &[]);
        assert_debug_only_clean("PacerSnapshot", &snap, &[]);
        assert_debug_only_clean("ConnectBurstPacer", &pacer, &[]);

        let mut rstate = RetryState::new(backoff_policy, target_hash);
        let _ = rstate.next_delay();
        assert_debug_only_clean("RetryState", &rstate, &[]);

        let exhausted: Result<(), RetryError<RedactedNetworkError>> =
            block_on_ready(retry_with_backoff(
                backoff_policy,
                target_hash,
                pending::<()>(),
                |_| ready(()),
                |e: &RedactedNetworkError| e.cause.transient,
                |attempt| {
                    ready(Err(RedactedNetworkError {
                        attempt,
                        cause: RedactedNetworkCause {
                            target_hash,
                            transient: true,
                        },
                    }))
                },
            ));
        let err_ex = exhausted.unwrap_err();
        assert_debug_only_clean("RetryError::Exhausted", &err_ex, &[]);
        if let RetryError::Exhausted { last_error, .. } = &err_ex {
            assert_error_chain_clean("RedactedNetworkError", last_error, &[]);
        }
    }
    for slot in 0..(FAIR_TARGET_SLOTS + 8) {
        let canary = &SECRET_CANARIES[slot % SECRET_CANARIES.len()];
        let _ = pacer.try_acquire_host(9_000, &format!("slot-{slot}:{}", canary.raw));
    }
    assert_debug_only_clean("PacerSnapshot(post_evict)", &pacer.snapshot(9_000), &[]);

    // 2. hexu-home-api + hexu-paseo-home-plugin.
    for canary in &SECRET_CANARIES {
        let unix_path = format!(" /srv/hexu/{}/home ", canary.raw);
        let nul_path = format!("/srv/{}\0tail", canary.raw);
        let env = HexuHomeEnv {
            platform: HomePlatform::Unix,
            user_home: unix_path.as_str(),
            cwd: unix_path.as_str(),
            cli_home: Some(unix_path.as_str()),
            hexu_home: Some(unix_path.as_str()),
            paseo_home: Some(nul_path.as_str()),
        };
        if let Err(err) = env.sanitize() {
            assert_error_chain_clean("HomeEnvError(sanitize)", &err, &[]);
        }
        match env.resolve_env_precedence() {
            Ok(s) => {
                let s: SanitizedHomeEnv<'_> = s;
                assert!(s.to_string().contains(REDACTED_HOME_VALUE));
                assert_display_and_debug_clean("SanitizedHomeEnv", &s, &[]);
                assert_display_and_debug_clean("HomeEnvSource", &s.source(), &[]);
            }
            Err(err) => assert_error_chain_clean("HomeEnvError(resolve)", &err, &[]),
        }
        let env_diag: HomeEnvDiagnostic = env.diagnose_env();
        let res_diag: HomeResolutionDiagnostic = env.diagnose_resolution(
            HomeProbe {
                server_paseo_present: true,
                ..HomeProbe::default()
            },
            ConflictProbe::default(),
        );
        assert_display_and_debug_clean("HomeEnvDiagnostic", &env_diag, &[]);
        assert_display_and_debug_clean("HomeResolutionDiagnostic", &res_diag, &[]);
        if let Some(res) = res_diag.resolution() {
            let r: HomeResolution = res;
            assert_display_and_debug_clean("HomeResolution", &r, &[]);
            assert_display_and_debug_clean("HomeSelection", &r.selection, &[]);
            assert_display_and_debug_clean("PreflightStatus", &r.preflight, &[]);
        }
        let nul_err = resolve_home_env(Some(&nul_path), None, Some("/users/u")).unwrap_err();
        assert_error_chain_clean("resolve_home_env(nul)", &nul_err, &[]);
        assert_display_and_debug_clean("HexuHomeSource", &HexuHomeSource::HexuHomeEnv, &[]);
        let explicit =
            HomeEnvError::new(HomeEnvVar::PaseoHome, HomeEnvErrorKind::ContainsControlChar);
        assert_error_chain_clean("HomeEnvError(explicit)", &explicit, &[]);

        for bad_target in [
            format!("C:\\Users\\{}\0\\paseo", canary.raw),
            format!(r"C:\Users\{}\..\paseo", canary.raw),
            format!(r"C:\Users\{}\.\paseo", canary.raw),
            format!(r"C:\Users\{}\{}", canary.raw, "x".repeat(9_000)),
        ] {
            let j_err = paths::build_junction_reparse_buffer(&bad_target).unwrap_err();
            assert_error_chain_clean("build_junction_reparse_buffer(err)", &j_err, &[]);
        }
    }

    // 3. hexu-plugin-api.
    trait DummySvc: Send + Sync {}
    struct DummyImpl;
    impl DummySvc for DummyImpl {}
    struct FailMountPlugin(&'static str);
    impl Plugin for FailMountPlugin {
        fn id(&self) -> &'static str {
            "inst-fail-plug"
        }
        fn mount(&self, context: Context<'_>) -> io::Result<Exports> {
            assert_debug_only_clean("Context(mount)", &context, &[]);
            Err(io::Error::other(self.0))
        }
    }

    for (idx, canary) in SECRET_CANARIES.iter().enumerate() {
        let next = &SECRET_CANARIES[(idx + 1) % SECRET_CANARIES.len()];
        for err in [
            PlanError::InvalidName(canary.raw.to_owned()),
            PlanError::DuplicateInstance(canary.raw.to_owned()),
            PlanError::UnknownPin(canary.raw.to_owned()),
            PlanError::Missing {
                consumer: canary.raw.to_owned(),
                service: next.raw.to_owned(),
                version: v(1),
                provider: Some(canary.raw.to_owned()),
            },
            PlanError::Ambiguous {
                consumer: canary.raw.to_owned(),
                service: canary.raw.to_owned(),
                candidates: vec![canary.raw.to_owned(), next.raw.to_owned()],
            },
            PlanError::Cycle(vec![canary.raw.to_owned(), next.raw.to_owned()]),
        ] {
            assert_error_chain_clean("PlanError", &err, &[]);
            let diag: ResolutionDiagnostic = err.diagnostic();
            assert_display_and_debug_clean("ResolutionDiagnostic", &diag, &[]);
            assert!(
                format!("{err:?}").contains(PLUGIN_REDACTED) || matches!(err, PlanError::Cycle(_))
            );
        }

        let prov_id = valid_name_with_marker("prov", canary);
        let cons_id = valid_name_with_marker("cons", next);
        let svc_name = valid_name_with_marker("svc", canary);
        let lease_res = valid_name_with_marker("lease", canary);
        let extra = [
            prov_id.as_str(),
            cons_id.as_str(),
            svc_name.as_str(),
            lease_res.as_str(),
        ];

        let make_dep = || Deployment {
            instances: vec![
                Instance {
                    id: prov_id.clone(),
                    plugin: valid_name_with_marker("plug-p", canary),
                    provides: BTreeMap::from([(svc_name.clone(), v(1))]),
                    needs: BTreeMap::new(),
                },
                Instance {
                    id: cons_id.clone(),
                    plugin: valid_name_with_marker("plug-c", next),
                    provides: BTreeMap::new(),
                    needs: BTreeMap::from([(
                        svc_name.clone(),
                        Need {
                            version: v(1),
                            provider: Some(prov_id.clone()),
                            optional: false,
                        },
                    )]),
                },
            ],
            pins: BTreeSet::from([prov_id.clone()]),
        };

        let plan = make_dep().resolve().unwrap();
        assert_display_and_debug_clean("Plan", &plan, &extra);
        assert_display_and_debug_clean("PlanSummary", &plan.diagnostic(), &extra);

        let start_err: StartError<io::Error> = make_dep()
            .resolve()
            .unwrap()
            .start::<(), io::Error>(|_, _| Err(io::Error::other(canary.raw)))
            .unwrap_err();
        assert_error_chain_clean("StartError", &start_err, &extra);

        let mut reg: Registry<usize> = plan.start(|_, _| Ok::<usize, io::Error>(idx)).unwrap();
        assert_display_and_debug_clean("Registry", &reg, &extra);
        assert_display_and_debug_clean("RegistrySummary", &reg.diagnostic(), &extra);
        let disp: LookupDisposition = reg.diagnose_service(&cons_id, &svc_name);
        assert_display_and_debug_clean("LookupDisposition", &disp, &extra);

        let mut lease = reg.acquire(&prov_id, &lease_res).unwrap();
        assert_display_and_debug_clean("Lease", &lease, &extra);
        assert_display_and_debug_clean("LeaseId", &lease.id(), &extra);

        let dup_err: LeaseError = reg.acquire(&prov_id, &lease_res).unwrap_err();
        assert_error_chain_clean("LeaseError::Duplicate", &dup_err, &extra);
        let sum: BlockerSummary = reg.blocker_summary(&prov_id);
        assert_display_and_debug_clean("BlockerSummary", &sum, &extra);
        for b in reg.blockers(&prov_id) {
            let _: Blocker<'_> = b;
            assert_display_and_debug_clean("Blocker", &b, &extra);
        }
        reg.release(&mut lease).unwrap();
        let stale_err: LeaseError = reg.release(&mut lease).unwrap_err();
        assert_error_chain_clean("LeaseError::Stale", &stale_err, &extra);

        let contract: Contract<dyn DummySvc> = Contract::new(canary.raw, 1);
        assert_display_and_debug_clean("Contract", &contract, &[]);
        let mut exports = Exports::default();
        let cdiag: ContractDiagnostic = exports.diagnose(&contract);
        let _: ContractDisposition = cdiag.disposition;
        assert_display_and_debug_clean("ContractDiagnostic", &cdiag, &[]);
        if let Err(err) = exports.provide(Contract::new(canary.raw, 0), Arc::new(DummyImpl)) {
            assert_error_chain_clean("Exports::provide(v0)", &err, &[]);
        }

        let mut catalog = Catalog::default();
        catalog.register(FailMountPlugin(canary.raw)).unwrap();
        let host_err: HostError = catalog
            .start(Deployment {
                instances: vec![Instance {
                    id: prov_id.clone(),
                    plugin: "inst-fail-plug".into(),
                    provides: BTreeMap::new(),
                    needs: BTreeMap::new(),
                }],
                pins: BTreeSet::new(),
            })
            .unwrap_err();
        let host_diag: HostErrorDiagnostic = host_err.diagnostic();
        assert_error_chain_clean("HostError", &host_err, &extra);
        assert_display_and_debug_clean("HostErrorDiagnostic", &host_diag, &extra);

        let bad_pkg = json!({ "name": canary.raw });
        for bad_manifest in [
            json!(canary.raw),
            json!({ "wasm": { "abi": 99, "ui": format!("{}.wasm", canary.raw) } }),
            json!({ "wasm": { "abi": 1, "ui": format!("../{}.wasm", canary.raw) } }),
            json!({ "wasm": { "abi": 1 } }),
        ] {
            let manifest_err: ManifestError =
                adapters::discover(&bad_manifest, &bad_pkg, &[canary.raw]).unwrap_err();
            assert_error_chain_clean("ManifestError", &manifest_err, &[]);
        }
    }

    // 4. hexu-updates-selection-* & hexu-updates-replacement-*.
    for (idx, canary) in SECRET_CANARIES.iter().enumerate() {
        let _ = is_safe_tag(canary.raw);
        let cand = ReleaseCandidate {
            tag: canary.raw,
            draft: false,
            prerelease: false,
            has_required_asset: true,
        };
        assert_debug_only_clean("ReleaseCandidate", &cand, &[]);

        match inspect_tag_for_component(canary.raw, ReleaseComponent::Installer) {
            Ok(insp) => {
                let _: TagInspection = insp;
                assert_debug_only_clean("TagInspection", &insp, &[]);
            }
            Err(reason) => {
                let _: TagRejectionReason = reason;
                assert_display_and_debug_clean("TagRejectionReason", &reason, &[]);
            }
        }
        if let Err(reason) =
            inspect_candidate_for_component(cand, ReleaseChannel::Stable, ReleaseComponent::Cli)
        {
            assert_display_and_debug_clean("TagRejectionReason(cand)", &reason, &[]);
        }

        let valid_tag = format!("hexu-v1.1.{}", (idx % 50) + 1);
        let cands = [
            cand,
            ReleaseCandidate {
                tag: &valid_tag,
                draft: false,
                prerelease: false,
                has_required_asset: true,
            },
        ];
        let _ = UpdatesSelectionPlugin.select_release_for_component(
            &cands,
            ReleaseChannel::Stable,
            ReleaseComponent::Cli,
        );
        let (_, summary): (Option<&str>, ReleaseSelectionSummary) =
            select_component_release_with_summary(
                &cands,
                ReleaseChannel::Stable,
                ReleaseComponent::Cli,
            );
        assert_eq!(
            summary,
            summarize_component_selection(&cands, ReleaseChannel::Stable, ReleaseComponent::Cli)
        );
        assert!(summary.counts_consistent());
        assert_display_and_debug_clean("ReleaseSelectionSummary", &summary, &[]);

        let feed: PackageFeed = UpdatesSelectionPlugin.package_feed(canary.raw);
        let action: NextAssetAction =
            resolve_next_asset_action(feed, AssetLookupOutcome::IntegrityError);
        assert_debug_only_clean("PackageFeed", &feed, &[]);
        assert_debug_only_clean("NextAssetAction", &action, &[]);

        let stage_err: StagingPathError = validate_staging_pair(
            &format!("/opt/{}/../hexu", canary.raw),
            &format!("/tmp/{}/.stage", canary.raw),
            ReplacementPlatform::Posix,
        )
        .unwrap_err();
        assert_display_and_debug_clean("StagingPathError", &stage_err, &[]);
        let _ = parse_backup_slot_name("hexu", canary.raw, ReplacementPlatform::Posix);

        let retry: RetryDecision = UpdatesReplacementPlugin
            .retry_decision(WIN_ERROR_SHARING_VIOLATION, RETRY_DEADLINE_MS - 1);
        let next_state: ReplacementState = UpdatesReplacementPlugin
            .transition(ReplacementState::Start, ReplacementEvent::SlotAllocated);
        let effect: StepEffect = UpdatesReplacementPlugin.effect(next_state);
        let slot = UpdatesReplacementPlugin.select_backup_slot(&[SlotProbe {
            slot: BackupSlot::Numbered(1),
            reclaimable: true,
        }]);
        let _ = UpdatesReplacementPlugin.select_recovery_backup(&[BackupCandidate {
            slot: BackupSlot::Numbered(DEFAULT_NUMBERED_SLOT_COUNT),
            readable: true,
            modified_at: 1,
        }]);
        let posix_err: PosixRenameError = classify_posix_errno(26);
        let fallback: RenameFallbackAction = plan_posix_rename_fallback(posix_err, true, true, 0);
        let rollback: RollbackDisposition = classify_rollback_disposition(false, true, true, false);
        assert_debug_only_clean("PosixRenameError", &posix_err, &[]);
        assert_debug_only_clean("RollbackDisposition", &rollback, &[]);

        let rep_diag = ReplacementDiagnostic {
            platform: ReplacementPlatform::Posix,
            state: next_state,
            effect,
            allocated_slot: slot,
            retry_decision: Some(retry),
            staging_error: Some(stage_err),
            posix_fallback: Some(fallback),
        };
        assert_display_and_debug_clean("ReplacementDiagnostic", &rep_diag, &[]);

        let chained = ChainedDiagnosticError {
            label: "updates-replacement",
            source: RedactedSummaryCause { summary: rep_diag },
        };
        assert_error_chain_clean("ChainedDiagnosticError(replacement)", &chained, &[]);

        let owner_id = fnv1a_64(canary.raw.as_bytes()).max(1);
        let old_owner_id = if owner_id == 1 { 2 } else { 1 };
        let cas_ver = (fnv1a_64(canary.marker.as_bytes()) % 1_000_000).max(2);
        let rec: DurableOwnerObservation = DurableOwnerRecord {
            epoch: 2,
            owner_candidate_id: owner_id,
            cas_version: cas_ver,
        };
        let res = DurableOwnerResolution::resolve(1, 2, owner_id, 1, rec);
        let raw_old_res = DurableOwnerResolution::resolve(
            1,
            2,
            owner_id,
            1,
            DurableOwnerRecord {
                epoch: 1,
                owner_candidate_id: old_owner_id,
                cas_version: cas_ver,
            },
        );
        assert_eq!(raw_old_res, DurableOwnerResolution::PendingFenceRequired);
        let aborted = TaggedOwnerEvidence {
            status: DurableRecordStatus::Aborted,
            owner_epoch: 1,
            owner_candidate_id: old_owner_id,
            cas_version: cas_ver,
            attempt_epoch: 2,
            attempt_candidate_id: owner_id,
            attempt_predecessor_cas_version: 1,
        };
        let aborted_res = DurableOwnerResolution::resolve_tagged(1, 2, owner_id, 1, aborted);
        assert_eq!(aborted_res, DurableOwnerResolution::OldStillOwnsFenced);
        let receipt: DurableCommitReceipt = rec.to_commit_receipt();
        let outcome = DurableCommitOutcome::Confirmed(receipt);
        let mut fsm = FencedHandoverState::new(1, 2, owner_id, 1);
        let _ = fsm.prepare_standby();
        let _ = fsm.begin_quiesce();
        assert_display_and_debug_clean("HandoverPhase", &fsm.phase(), &[]);
        assert_debug_only_clean("DurableOwnerRecord", &rec, &[]);
        assert_display_and_debug_clean("DurableOwnerResolution", &res, &[]);
        assert_display_and_debug_clean("DurableOwnerResolution(raw_old)", &raw_old_res, &[]);
        assert_display_and_debug_clean("DurableRecordStatus", &aborted.status, &[]);
        assert_debug_only_clean("TaggedOwnerEvidence", &aborted, &[]);
        assert_display_and_debug_clean("DurableOwnerResolution(aborted)", &aborted_res, &[]);
        assert_debug_only_clean("DurableCommitReceipt", &receipt, &[]);
        assert_display_and_debug_clean("DurableCommitOutcome", &outcome, &[]);
        assert_debug_only_clean("FencedHandoverState", &fsm, &[]);
    }
}

#[test]
fn installer_binary_error_surface_redacts_all_32_canaries() {
    let tmp = tempfile::tempdir().expect("tempdir");

    for canary in &SECRET_CANARIES {
        let encoded = percent_encode_component(canary.raw);
        let extra = [encoded.as_str()];

        let bad_flag = format!(
            "--bogus=https://u:{encoded}@objects.githubusercontent.com/bin?token={encoded}#offer={encoded}"
        );
        let output = Command::new(INSTALLER_BIN)
            .arg(&bad_flag)
            .stdin(Stdio::null())
            .env("HEXU_GITHUB", "http://127.0.0.1:9")
            .env("HEXU_PREFIX", tmp.path().join("prefix"))
            .env("HOME", tmp.path())
            .env("USERPROFILE", tmp.path())
            .env("PASEO_HOME", tmp.path().join("paseo-home"))
            .env("HEXU_HOME", tmp.path().join("hexu-home"))
            .env("HEXU_INSTALLER_NO_SYSTEM", "1")
            .output()
            .expect("run hexu-installer binary");

        assert_eq!(output.status.code(), Some(2), "canary={}", canary.id);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_rendered_clean("hexu-installer::stdout", &stdout, &extra, true);
        assert_rendered_clean("hexu-installer::stderr", &stderr, &extra, true);
        assert!(
            stderr.contains("unknown option:"),
            "unexpected stderr for {}: {stderr:?}",
            canary.id
        );
    }
}
