#![forbid(unsafe_code)]
//! Wave 5 exhaustive 84-scalar Unicode, Trojan-Source BiDi, control-scalar,
//! and multi-byte UTF-8 boundary integration test matrix for `hexu-installer` (`--locked`).
//!
//! Covers:
//! - Full 84-scalar hostile corpus:
//!   * All 12 UAX #9 BiDi formatting scalars (`U+061C`, `U+200E`, `U+200F`,
//!     `U+202A..=U+202E`, `U+2066..=U+2069`) plus 8 adjacent boundary neighbors
//!   * All 33 ASCII C0 (`0x00..=0x1F`) + DEL (`0x7F`) scalars
//!   * All 32 Unicode C1 (`U+0080..=U+009F`) control scalars
//!   * All 7 separators & invisible formatters (`U+2028` LS, `U+2029` PS,
//!     `U+FEFF` BOM, `U+200B` ZWSP, `U+200C` ZWNJ, `U+200D` ZWJ, `U+2060` WJ)
//! - Paired Trojan-Source multi-scalar attack sequences (CVE-2021-42574 variants)
//! - Multi-byte UTF-8 (2-, 3-, and 4-byte) boundary offsets
//! - Every `hexu-installer` public surface (`fs_ops`, `net`, `backoff`, `Args`,
//!   `init_core_services`, `hexu-installer` binary) and all locked `hexu-*` Core
//!   crates (`hexu-home-api`, `hexu-paseo-home-plugin`, `hexu-network`,
//!   `hexu-plugin-api`, `hexu-updates-selection-*`, `hexu-updates-replacement-*`)
//! - Fail-closed validation/redaction with ZERO raw BiDi/control/invisible scalars
//!   surviving into `Display`, `Debug`, `{:#?}`, `fmt::Write`, or `Error::source()`
//! - Bit-exact 2-pass 64-bit FNV-1a determinism across every test suite.

use hexu_home_api::{
    ConflictProbe, HexuHomeEnv, HexuHomeService, HexuHomeSource, HomeEnvDiagnostic, HomeEnvError,
    HomeEnvErrorKind, HomeEnvSource, HomeEnvVar, HomePlatform, HomeProbe, HomeResolutionDiagnostic,
    PaseoHomeService, REDACTED_HOME_VALUE, SanitizedHomeEnv, contains_control_char,
    contains_nul_byte, env_policy as home_env_policy, resolve_home_env, sanitize_env_value,
    sanitize_optional_env_value,
};
use hexu_installer::{
    Args,
    backoff::seed_from_str,
    fs_ops::{
        InstallerError, MAX_EXTRACT_DEPTH, REDACTED as INSTALLER_REDACTED, ensure_within_root,
        has_secret_pattern, is_safe_archive_entry_path, redact_secrets, sanitize_url_for_error,
        validate_archive_entry_path,
    },
    init_core_services,
    net::{
        PACKAGES_REPO, RedirectRejectReason, is_canonical_component_tag, is_valid_release_tag,
        parse_retry_after_at, resolve_and_validate_redirect, resolve_ui_latest_fallback, safe_tag,
        select_daemon_from_list, select_from_list, select_ui_from_lists, validate_redirect_target,
    },
};
use hexu_network::{
    BackoffPolicy, BurstPacerConfig, ConnectBurstPacer, FAIR_TARGET_SLOTS, MIN_BACKOFF_DELAY,
    PaceDecision, PacerSnapshot, RetryError, RetryState, retry_with_backoff,
};
use hexu_paseo_home_plugin::{
    PaseoHomePlugin,
    paths::{
        build_junction_reparse_buffer, format_windows_path_entry, merge_windows_path, non_blank,
        normalize_windows_path, normalize_windows_path_key, same_windows_path,
        strip_verbatim_prefix,
    },
    paths_policy as home_paths_policy,
};
use hexu_plugin_api::{
    REDACTED as PLUGIN_REDACTED,
    adapters::{self, ManifestError},
    host::{
        Catalog, Context, Contract, ContractDiagnostic, Exports, HostError, HostErrorDiagnostic,
        Plugin,
    },
    is_valid_name, lease_policy,
    lifecycle::{Blocker, BlockerSummary},
    registry::{
        Deployment, Instance, LeaseError, LookupDisposition, PlanError, Registry,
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
    classify_rollback_disposition, is_valid_numbered_backup_slot, parse_backup_slot_name,
    plan_posix_rename_fallback, staging_policy, validate_staging_pair,
};
use hexu_updates_selection_api::{
    AssetLookupOutcome, NextAssetAction, PackageFeed, ReleaseCandidate, ReleaseChannel,
    ReleaseComponent, ReleaseSelectionSummary, TagInspection, TagRejectionReason,
    UpdatesSelectionService, compare_release_rank, compare_release_tags,
    diagnostic_policy as sel_diag, inspect_candidate_for_component, inspect_tag_for_component,
    is_safe_tag, resolve_next_asset_action, select_component_release_with_summary,
    summarize_component_selection,
};
use hexu_updates_selection_plugin::{UpdatesSelectionPlugin, component_policy as sel_comp_policy};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fmt::{self, Write as _},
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

const FNV1A_OFFSET_BASIS: u64 = 0xCBF2_9CE4_8422_2325;
const FNV1A_PRIME: u64 = 0x0000_0100_0000_01B3;

/// All 12 UAX #9 Unicode BiDi formatting scalars (Trojan Source).
const BIDI_SCALARS: [(char, &str); 12] = [
    ('\u{061C}', "ALM"),
    ('\u{200E}', "LRM"),
    ('\u{200F}', "RLM"),
    ('\u{202A}', "LRE"),
    ('\u{202B}', "RLE"),
    ('\u{202C}', "PDF"),
    ('\u{202D}', "LRO"),
    ('\u{202E}', "RLO"),
    ('\u{2066}', "LRI"),
    ('\u{2067}', "RLI"),
    ('\u{2068}', "FSI"),
    ('\u{2069}', "PDI"),
];

/// Immediate adjacent scalars around every UAX #9 BiDi range.
const BIDI_BOUNDARY_NEIGHBORS: [char; 8] = [
    '\u{061B}', '\u{061D}', '\u{200D}', '\u{2010}', '\u{2029}', '\u{202F}', '\u{2065}', '\u{206A}',
];

/// Unicode line/paragraph separators, BOM, and zero-width invisible formatters (7 scalars).
const FORMAT_AND_SEPARATOR_SCALARS: [(char, &str); 7] = [
    ('\u{2028}', "LS"),
    ('\u{2029}', "PS"),
    ('\u{FEFF}', "BOM"),
    ('\u{200B}', "ZWSP"),
    ('\u{200C}', "ZWNJ"),
    ('\u{200D}', "ZWJ"),
    ('\u{2060}', "WJ"),
];

/// Paired Trojan-Source multi-scalar attack payloads (CVE-2021-42574 variants + mixed classes).
const TROJAN_SOURCE_SEQUENCES: [(&str, &str); 10] = [
    (
        "rlo_comment_out",
        "safe-\u{202E} }/*\u{2066}W5_INST_01\u{2069}\u{202C}",
    ),
    (
        "nested_lri_rli_pdi",
        "\u{2066}hexu\u{2067}W5_INST_02\u{2069}\u{2069}",
    ),
    (
        "fsi_lro_rlo_override",
        "\u{2068}\u{202D}admin\u{202E}W5_INST_03\u{202C}\u{2069}",
    ),
    (
        "lre_rle_pdf_pair",
        "\u{202A}release\u{202B}W5_INST_04\u{202C}\u{202C}",
    ),
    (
        "alm_lrm_rlm_prefix",
        "\u{061C}\u{200E}\u{200F}paseo-tidy-W5_INST_05",
    ),
    (
        "bom_zw_splice",
        "\u{FEFF}hexu\u{200B}-\u{200C}v1\u{200D}\u{2060}W5_INST_06",
    ),
    (
        "ls_ps_line_injection",
        "name\u{2028}injected: W5_INST_07\u{2029}tail",
    ),
    (
        "c0_ansi_del_c1_csi",
        "val\x00\x1B[31mW5_INST_08\x7F\u{0085}\u{009B}2J",
    ),
    (
        "stretched_string_rlo_lri",
        "ok\u{202E}\u{2066}\"W5_INST_09\"\u{2069}\u{202C}end",
    ),
    (
        "all_classes_combined",
        "\u{FEFF}\u{202E}\u{2067}\x01\r\n\x7F\u{0080}\u{009F}\u{2028}\u{200B}W5_INST_10\u{2069}\u{202C}",
    ),
];

/// Representative 2-, 3-, and 4-byte UTF-8 scalars for boundary offset sweeps.
const MULTIBYTE_PROBES: [(char, usize, &str); 12] = [
    ('\u{0085}', 2, "c1_nel_2b"),
    ('\u{00E9}', 2, "latin_e_acute_2b"),
    ('\u{0430}', 2, "cyrillic_a_homoglyph_2b"),
    ('\u{061C}', 2, "bidi_alm_2b"),
    ('\u{200B}', 3, "zwsp_3b"),
    ('\u{2028}', 3, "line_sep_3b"),
    ('\u{202E}', 3, "bidi_rlo_3b"),
    ('\u{2066}', 3, "bidi_lri_3b"),
    ('\u{4E2D}', 3, "cjk_zhong_3b"),
    ('\u{FEFF}', 3, "bom_3b"),
    ('\u{1F680}', 4, "emoji_rocket_4b"),
    ('\u{10FFFF}', 4, "unicode_max_4b"),
];

const STATIC_HOSTILE_NAMES: [&str; 24] = [
    "svc\u{061C}alm",
    "svc\u{200E}lrm",
    "svc\u{200F}rlm",
    "svc\u{202A}lre",
    "svc\u{202B}rle",
    "svc\u{202C}pdf",
    "svc\u{202D}lro",
    "svc\u{202E}rlo",
    "svc\u{2066}lri",
    "svc\u{2067}rli",
    "svc\u{2068}fsi",
    "svc\u{2069}pdi",
    "svc\x00nul",
    "svc\x1Besc",
    "svc\r\ncrlf",
    "svc\x7Fdel",
    "svc\u{0080}c1min",
    "svc\u{0085}nel",
    "svc\u{009B}csi",
    "svc\u{009F}c1max",
    "svc\u{2028}ls\u{2029}ps",
    "svc\u{FEFF}\u{200B}\u{200C}\u{200D}\u{2060}zw",
    "svc-é-а-中-🚀",
    "é\u{202E}中\u{2066}🚀\u{2069}\u{202C}",
];

fn ascii_c0_and_del() -> Vec<char> {
    (0x00u32..=0x1Fu32)
        .chain(std::iter::once(0x7Fu32))
        .map(|cp| char::from_u32(cp).expect("valid ASCII C0/DEL scalar"))
        .collect()
}

fn unicode_c1() -> Vec<char> {
    (0x80u32..=0x9Fu32)
        .map(|cp| char::from_u32(cp).expect("valid Unicode C1 scalar"))
        .collect()
}

/// Full 84-scalar hostile corpus: 12 BiDi + 33 C0/DEL + 32 C1 + 7 LS/PS/BOM/ZW*.
fn all_84_hostile_scalars() -> Vec<(char, String)> {
    let mut out = Vec::with_capacity(84);
    for &(ch, label) in &BIDI_SCALARS {
        out.push((ch, format!("bidi_{label}_U+{:04X}", ch as u32)));
    }
    for ch in ascii_c0_and_del() {
        out.push((ch, format!("c0_del_U+{:04X}", ch as u32)));
    }
    for ch in unicode_c1() {
        out.push((ch, format!("c1_U+{:04X}", ch as u32)));
    }
    for &(ch, label) in &FORMAT_AND_SEPARATOR_SCALARS {
        out.push((ch, format!("fmt_{label}_U+{:04X}", ch as u32)));
    }
    out
}

#[inline]
fn is_forbidden_output_scalar(ch: char, allow_pretty_lf: bool) -> bool {
    if allow_pretty_lf && ch == '\n' {
        return false;
    }
    let cp = ch as u32;
    cp <= 0x1F
        || cp == 0x7F
        || (0x80..=0x9F).contains(&cp)
        || (0x202A..=0x202E).contains(&cp)
        || (0x2066..=0x2069).contains(&cp)
        || matches!(
            cp,
            0x061C | 0x200B | 0x200C | 0x200D | 0x200E | 0x200F | 0x2028 | 0x2029 | 0x2060 | 0xFEFF
        )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fnv1a64(u64);

impl Fnv1a64 {
    const fn new() -> Self {
        Self(FNV1A_OFFSET_BASIS)
    }

    #[inline]
    fn write_bytes(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(FNV1A_PRIME);
        }
        self.0 = h;
    }

    #[inline]
    fn write_u8(&mut self, v: u8) {
        self.write_bytes(&[v]);
    }

    #[inline]
    fn write_bool(&mut self, v: bool) {
        self.write_u8(u8::from(v));
    }

    #[inline]
    fn write_u32(&mut self, v: u32) {
        self.write_bytes(&v.to_le_bytes());
    }

    #[inline]
    fn write_u64(&mut self, v: u64) {
        self.write_bytes(&v.to_le_bytes());
    }

    #[inline]
    fn write_usize(&mut self, v: usize) {
        self.write_u64(v as u64);
    }

    #[inline]
    fn write_str(&mut self, s: &str) {
        self.write_usize(s.len());
        self.write_bytes(s.as_bytes());
    }

    const fn finish(self) -> u64 {
        self.0
    }
}

fn reference_fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h = Fnv1a64::new();
    h.write_bytes(bytes);
    h.finish()
}

#[derive(Default)]
struct FmtCapture {
    buf: String,
}

impl fmt::Write for FmtCapture {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.buf.push_str(s);
        Ok(())
    }
}

fn assert_clean_output(
    surface: &str,
    rendered: &str,
    forbidden_needles: &[&str],
    allow_pretty_lf: bool,
    hasher: &mut Fnv1a64,
) {
    if let Some(ch) = rendered
        .chars()
        .find(|&c| is_forbidden_output_scalar(c, allow_pretty_lf))
    {
        panic!(
            "{surface}: raw forbidden scalar U+{:04X} survived in {rendered:?}",
            ch as u32
        );
    }
    for &needle in forbidden_needles {
        if !needle.is_empty() {
            assert!(
                !rendered.contains(needle),
                "{surface}: forbidden needle {needle:?} leaked in {rendered:?}"
            );
        }
    }
    hasher.write_str(rendered);
}

fn verify_display_debug_write<T: fmt::Display + fmt::Debug>(
    surface: &str,
    value: &T,
    forbidden_needles: &[&str],
    hasher: &mut Fnv1a64,
) {
    let disp = format!("{value}");
    let dbg = format!("{value:?}");
    let pretty = format!("{value:#?}");

    let mut sink_disp = FmtCapture::default();
    write!(&mut sink_disp, "{value}").expect("fmt::Write Display");
    assert_eq!(
        sink_disp.buf, disp,
        "{surface}: fmt::Write Display diverged"
    );

    let mut sink_dbg = FmtCapture::default();
    write!(&mut sink_dbg, "{value:?}").expect("fmt::Write Debug");
    assert_eq!(sink_dbg.buf, dbg, "{surface}: fmt::Write Debug diverged");

    assert_clean_output(
        &format!("{surface}::Display"),
        &disp,
        forbidden_needles,
        false,
        hasher,
    );
    assert_clean_output(
        &format!("{surface}::Debug"),
        &dbg,
        forbidden_needles,
        false,
        hasher,
    );
    assert_clean_output(
        &format!("{surface}::PrettyDebug"),
        &pretty,
        forbidden_needles,
        true,
        hasher,
    );
    assert_clean_output(
        &format!("{surface}::fmt::Write"),
        &sink_disp.buf,
        forbidden_needles,
        false,
        hasher,
    );
}

fn verify_debug_write<T: fmt::Debug>(
    surface: &str,
    value: &T,
    forbidden_needles: &[&str],
    hasher: &mut Fnv1a64,
) {
    let dbg = format!("{value:?}");
    let pretty = format!("{value:#?}");

    let mut sink_dbg = FmtCapture::default();
    write!(&mut sink_dbg, "{value:?}").expect("fmt::Write Debug");
    assert_eq!(sink_dbg.buf, dbg, "{surface}: fmt::Write Debug diverged");

    assert_clean_output(
        &format!("{surface}::Debug"),
        &dbg,
        forbidden_needles,
        false,
        hasher,
    );
    assert_clean_output(
        &format!("{surface}::PrettyDebug"),
        &pretty,
        forbidden_needles,
        true,
        hasher,
    );
    assert_clean_output(
        &format!("{surface}::fmt::Write"),
        &sink_dbg.buf,
        forbidden_needles,
        false,
        hasher,
    );
}

fn verify_error_chain(
    surface: &str,
    err: &(dyn Error + 'static),
    forbidden_needles: &[&str],
    hasher: &mut Fnv1a64,
) {
    let mut depth = 0usize;
    let mut current: Option<&dyn Error> = Some(err);
    while let Some(node) = current {
        let label = if depth == 0 {
            surface.to_owned()
        } else {
            format!("{surface}::source[{depth}]")
        };
        let disp = format!("{node}");
        let dbg = format!("{node:?}");
        let pretty = format!("{node:#?}");

        let mut sink = FmtCapture::default();
        write!(&mut sink, "{node}").expect("fmt::Write Error");
        assert_eq!(sink.buf, disp, "{label}: fmt::Write diverged");

        assert_clean_output(
            &format!("{label}::Display"),
            &disp,
            forbidden_needles,
            false,
            hasher,
        );
        assert_clean_output(
            &format!("{label}::Debug"),
            &dbg,
            forbidden_needles,
            false,
            hasher,
        );
        assert_clean_output(
            &format!("{label}::PrettyDebug"),
            &pretty,
            forbidden_needles,
            true,
            hasher,
        );

        hasher.write_usize(depth);
        current = node.source();
        depth += 1;
    }
}

fn verify_installer_error(
    surface: &str,
    err: &InstallerError,
    forbidden_needles: &[&str],
    hasher: &mut Fnv1a64,
) {
    assert_clean_output(
        &format!("{surface}::message"),
        &err.message,
        forbidden_needles,
        false,
        hasher,
    );
    if let Some(hint) = &err.hint {
        assert_clean_output(
            &format!("{surface}::hint"),
            hint,
            forbidden_needles,
            false,
            hasher,
        );
    }
    let disp = format!("{err}");
    let dbg = format!("{err:?}");
    let pretty = format!("{err:#?}");
    let mut sink = FmtCapture::default();
    write!(&mut sink, "{err}").expect("fmt::Write InstallerError");
    assert_eq!(sink.buf, disp);

    assert_clean_output(
        &format!("{surface}::Display"),
        &disp,
        forbidden_needles,
        err.hint.is_some(),
        hasher,
    );
    assert_clean_output(
        &format!("{surface}::Debug"),
        &dbg,
        forbidden_needles,
        false,
        hasher,
    );
    assert_clean_output(
        &format!("{surface}::PrettyDebug"),
        &pretty,
        forbidden_needles,
        true,
        hasher,
    );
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

fn floor_char_boundary(s: &str, max_bytes: usize) -> &str {
    if max_bytes >= s.len() {
        return s;
    }
    let mut idx = max_bytes;
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    &s[..idx]
}

fn build_boundary_probe(prefix_ascii: usize, ch: char, suffix_ascii: usize) -> String {
    let mut s = String::with_capacity(prefix_ascii + ch.len_utf8() + suffix_ascii);
    for _ in 0..prefix_ascii {
        s.push('a');
    }
    s.push(ch);
    for _ in 0..suffix_ascii {
        s.push('z');
    }
    s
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
struct RedactedNetCause {
    host_hash: u64,
    code: u16,
}

impl fmt::Display for RedactedNetCause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "redacted-net-cause(host_hash={:#018x}, code={})",
            self.host_hash, self.code
        )
    }
}

impl Error for RedactedNetCause {}

#[derive(Debug)]
struct RedactedNetError {
    attempt: u32,
    cause: RedactedNetCause,
}

impl fmt::Display for RedactedNetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "redacted-net-error(attempt={}, cause={})",
            self.attempt, self.cause
        )
    }
}

impl Error for RedactedNetError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.cause)
    }
}

trait DummyContractSvc: Send + Sync {}
struct DummyContractImpl;
impl DummyContractSvc for DummyContractImpl {}

struct FailingHostPlugin {
    plugin_id: &'static str,
    err_msg: String,
}

impl Plugin for FailingHostPlugin {
    fn id(&self) -> &'static str {
        self.plugin_id
    }

    fn mount(&self, _context: Context<'_>) -> io::Result<Exports> {
        Err(io::Error::other(self.err_msg.clone()))
    }
}

// ---------------------------------------------------------------------------
// 1. Corpus completeness & detector self-verification
// ---------------------------------------------------------------------------

#[test]
fn corpus_84_scalars_trojan_sequences_and_utf8_widths_are_complete() {
    init_core_services();

    let corpus = all_84_hostile_scalars();
    assert_eq!(corpus.len(), 84, "corpus must contain exactly 84 scalars");

    let unique: BTreeSet<char> = corpus.iter().map(|(c, _)| *c).collect();
    assert_eq!(
        unique.len(),
        84,
        "all 84 hostile scalars must be mutually distinct"
    );

    for &(ch, ref label) in &corpus {
        assert!(
            is_forbidden_output_scalar(ch, false),
            "scalar {label} (U+{:04X}) must be forbidden in compact output",
            ch as u32
        );
        if ch != '\n' {
            assert!(
                is_forbidden_output_scalar(ch, true),
                "scalar {label} (U+{:04X}) must be forbidden in pretty output",
                ch as u32
            );
        }
    }

    for safe in ['a', 'Z', '0', '-', '_', '.', 'é', '中', '🚀'] {
        assert!(!is_forbidden_output_scalar(safe, false));
    }

    let mut seen_widths = BTreeSet::new();
    for &(ch, expected_width, label) in &MULTIBYTE_PROBES {
        assert_eq!(
            ch.len_utf8(),
            expected_width,
            "UTF-8 byte length mismatch for {label}"
        );
        seen_widths.insert(expected_width);
    }
    assert_eq!(seen_widths, BTreeSet::from([2, 3, 4]));

    for &(name, payload) in &TROJAN_SOURCE_SEQUENCES {
        assert!(
            payload
                .chars()
                .any(|c| is_forbidden_output_scalar(c, false)),
            "Trojan-Source payload {name} must contain a hostile scalar"
        );
    }
}

// ---------------------------------------------------------------------------
// 2. hexu-installer fs_ops redaction, InstallerError, & archive/root path matrix
// ---------------------------------------------------------------------------

fn run_installer_fs_ops_matrix_pass(staging_root: &Path) -> u64 {
    init_core_services();
    let corpus = all_84_hostile_scalars();
    let mut hasher = Fnv1a64::new();

    // 2a. Full 84-scalar sweep across sanitize_url_for_error, redact_secrets,
    //     has_secret_pattern, InstallerError, is_safe_archive_entry_path,
    //     validate_archive_entry_path, and ensure_within_root.
    for (idx, &(ch, ref label)) in corpus.iter().enumerate() {
        let non_ws_raw = if ch.is_ascii_whitespace() {
            percent_encode_component(&format!("w5i{idx:02}{ch}sec"))
        } else {
            format!("w5i{idx:02}{ch}sec")
        };
        let needles = [non_ws_raw.as_str()];

        // Embedded inside URL userinfo, query token, and fragment.
        let hostile_url = format!(
            "https://u:{non_ws_raw}@objects.githubusercontent.com/releases/bin?token={non_ws_raw}#offer={non_ws_raw}"
        );
        assert!(has_secret_pattern(&hostile_url));
        let clean_url = sanitize_url_for_error(&hostile_url);
        assert_eq!(
            clean_url,
            "https://objects.githubusercontent.com/releases/bin"
        );
        assert_clean_output(
            &format!("sanitize_url_for_error({label})"),
            &clean_url,
            &needles,
            false,
            &mut hasher,
        );

        let diag_msg = format!(
            "fetch {hostile_url} failed (token={non_ws_raw}; authorization: Bearer {non_ws_raw})"
        );
        assert!(has_secret_pattern(&diag_msg));
        let scrubbed = redact_secrets(&diag_msg);
        assert!(scrubbed.contains(INSTALLER_REDACTED));
        assert_clean_output(
            &format!("redact_secrets({label})"),
            &scrubbed,
            &needles,
            false,
            &mut hasher,
        );

        let err = InstallerError::new("download", &diag_msg).hint(format!(
            "retry https://u:{non_ws_raw}@github.com/r?token={non_ws_raw}"
        ));
        verify_installer_error(
            &format!("InstallerError({label})"),
            &err,
            &needles,
            &mut hasher,
        );

        // Archive path validation: all 33 ASCII C0 + DEL MUST fail closed.
        let archive_rel = format!("bin/hexu{ch}item");
        let is_safe = is_safe_archive_entry_path(Path::new(&archive_rel));
        if (ch as u32) <= 0x1F || ch == '\x7F' {
            assert!(
                !is_safe,
                "archive path with ASCII control U+{:04X} must fail closed",
                ch as u32
            );
            let path_err = validate_archive_entry_path(Path::new(&archive_rel)).unwrap_err();
            verify_installer_error(
                &format!("validate_archive_entry_path({label})"),
                &path_err,
                &[archive_rel.as_str()],
                &mut hasher,
            );
            let root_err = ensure_within_root(staging_root, Path::new(&archive_rel)).unwrap_err();
            verify_installer_error(
                &format!("ensure_within_root({label})"),
                &root_err,
                &[archive_rel.as_str()],
                &mut hasher,
            );
        }

        // Forced path escape with hostile scalar MUST always fail closed with static clean message.
        let escape_rel = format!("../escape{ch}/hexu");
        assert!(!is_safe_archive_entry_path(Path::new(&escape_rel)));
        let esc_err = validate_archive_entry_path(Path::new(&escape_rel)).unwrap_err();
        verify_installer_error(
            &format!("validate_archive_entry_path(escape:{label})"),
            &esc_err,
            &[escape_rel.as_str()],
            &mut hasher,
        );

        hasher.write_u32(ch as u32);
        hasher.write_bool(is_safe);
    }

    // 2b. Paired Trojan-Source sequences scrubbed via URL & header redaction + Args::parse.
    for &(seq_name, payload) in &TROJAN_SOURCE_SEQUENCES {
        let safe_tok = percent_encode_component(payload);
        let url =
            format!("https://u:{safe_tok}@github.com/hexuai/hexu?token={safe_tok}#f={safe_tok}");
        let arg_err = Args::parse([format!("--unknown={url}")]).unwrap_err();
        verify_installer_error(
            &format!("Args::parse(trojan:{seq_name})"),
            &arg_err,
            &[payload, safe_tok.as_str()],
            &mut hasher,
        );
    }

    // 2c. Multi-byte UTF-8 boundary offsets around MAX_EXTRACT_DEPTH and redaction scans.
    for &(ch, width, label) in &MULTIBYTE_PROBES {
        for &offset in &[0usize, 1, 2, 3, 31, 63, 64] {
            let probe = build_boundary_probe(offset, ch, width);
            let cut = floor_char_boundary(&probe, offset.saturating_add(1));
            let msg = format!(
                "url https://u:{}@github.com/r?token={}#frag",
                percent_encode_component(cut),
                percent_encode_component(cut)
            );
            let scrubbed = redact_secrets(&msg);
            assert_clean_output(
                &format!("redact_secrets(mb:{label}:{offset})"),
                &scrubbed,
                &[],
                false,
                &mut hasher,
            );
        }
        // Depth > MAX_EXTRACT_DEPTH with multi-byte segment fails closed cleanly.
        let deep = format!(
            "{}/leaf{ch}",
            std::iter::repeat_n("d", MAX_EXTRACT_DEPTH + 1)
                .collect::<Vec<_>>()
                .join("/")
        );
        let deep_err = validate_archive_entry_path(Path::new(&deep)).unwrap_err();
        verify_installer_error(
            &format!("validate_archive_entry_path(deep:{label})"),
            &deep_err,
            &[],
            &mut hasher,
        );
    }

    hasher.finish()
}

#[test]
fn installer_fs_ops_redaction_and_path_84_scalar_utf8_matrix() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let pass1 = run_installer_fs_ops_matrix_pass(tmp.path());
    let pass2 = run_installer_fs_ops_matrix_pass(tmp.path());
    assert_eq!(
        pass1, pass2,
        "installer fs_ops matrix must be bit-exact across 2 passes"
    );
}

// ---------------------------------------------------------------------------
// 3. hexu-installer net (redirect, Retry-After, release selection, FNV-1a seed)
// ---------------------------------------------------------------------------

fn run_installer_net_matrix_pass() -> u64 {
    init_core_services();
    let corpus = all_84_hostile_scalars();
    let origin = "https://github.com/hexuai/hexu-cli/releases/download/hexu-v1.0.0/hexu-linux-x64";
    let mut hasher = Fnv1a64::new();

    for (idx, &(ch, ref label)) in corpus.iter().enumerate() {
        // 3a. Redirect host/scheme/credential validation: every hostile scalar in host MUST fail closed.
        let hostile_redirects = [
            format!("https://github{ch}.com/bin"),
            format!("//objects{ch}.githubusercontent.com/bin"),
            format!("https://u{ch}:p@objects.githubusercontent.com/bin"),
            format!("http://objects.githubusercontent.com/bin{ch}"),
            format!("javascript:alert({ch})"),
        ];
        for loc in &hostile_redirects {
            let reason: RedirectRejectReason = validate_redirect_target(origin, loc)
                .expect_err("hostile redirect target must fail closed");
            verify_debug_write(
                &format!("RedirectRejectReason({label})"),
                &reason,
                &[loc.as_str()],
                &mut hasher,
            );
            let err = resolve_and_validate_redirect(origin, loc).unwrap_err();
            verify_installer_error(
                &format!("resolve_and_validate_redirect({label})"),
                &err,
                &[loc.as_str()],
                &mut hasher,
            );
        }

        // 3b. Retry-After parser must reject all 84 hostile scalars fail-closed.
        let bad_ra_int = format!("12{ch}0");
        let bad_ra_date = format!("Wed, 21 Oct 2015 07:28:00{ch}GMT");
        assert!(
            parse_retry_after_at(&bad_ra_int, 1_700_000_000).is_none(),
            "Retry-After integer with {label} must fail closed"
        );
        assert!(
            parse_retry_after_at(&bad_ra_date, 1_700_000_000).is_none(),
            "Retry-After date with {label} must fail closed"
        );

        // 3c. Release selection helpers reject all 84 scalars in tags.
        let lead_hostile = format!("{ch}hexu-v1.0.0");
        assert!(!is_canonical_component_tag(&lead_hostile));
        let hostile_tag = format!("hexu-v1.0.0{ch}");
        assert!(!safe_tag(&hostile_tag));
        assert!(!is_valid_release_tag(&hostile_tag));

        let valid_cli = format!("hexu-v1.2.{}", (idx % 20) + 1);
        let list = [
            json!({
                "tag_name": hostile_tag,
                "draft": false,
                "prerelease": false,
                "assets": [{ "name": "hexu-linux-x64" }]
            }),
            json!({
                "tag_name": valid_cli,
                "draft": false,
                "prerelease": false,
                "assets": [{ "name": "hexu-linux-x64" }]
            }),
        ];
        assert_eq!(
            select_from_list(&list, "hexu-linux-x64", "hexu"),
            Some(valid_cli.as_str())
        );

        let pkg_list = [json!({
            "tag_name": format!("hexu-packages-v1.0.0{ch}"),
            "draft": false,
            "prerelease": false,
            "assets": [{ "name": "hexu-ui-linux-x64.AppImage" }]
        })];
        let ui_list = [json!({
            "tag_name": "hexu-ui-v1.1.0",
            "draft": false,
            "prerelease": false,
            "assets": [{ "name": "hexu-ui-linux-x64.AppImage" }]
        })];
        let ui_target = select_ui_from_lists(&pkg_list, &ui_list, "hexu-ui-linux-x64.AppImage")
            .expect("valid legacy UI release");
        assert_eq!(ui_target.tag, "hexu-ui-v1.1.0");
        assert_ne!(ui_target.repo, PACKAGES_REPO);

        let daemon_list = [
            json!({
                "tag_name": format!("hexu-server-v1.0.0{ch}"),
                "draft": false,
                "prerelease": false,
                "assets": [{ "name": "hexu-server-linux-x64" }]
            }),
            json!({
                "tag_name": "hexu-server-v1.0.1",
                "draft": false,
                "prerelease": false,
                "assets": [{ "name": "hexu-server-linux-x64" }]
            }),
        ];
        let d_target = select_daemon_from_list(&daemon_list, &["hexu-server-linux-x64".into()])
            .expect("valid daemon release");
        assert_eq!(d_target.tag, "hexu-server-v1.0.1");

        let fallback =
            resolve_ui_latest_fallback("hexu-ui-linux-x64.AppImage", &hostile_tag, |_, _, _| {
                panic!("unsafe tag must short-circuit before checksum callback")
            })
            .expect("unsafe tag returns Ok(None)");
        assert!(fallback.is_none());

        // 3d. backoff::seed_from_str exact FNV-1a parity across all 84 scalars.
        let seed_in = format!("https://github.com/hexuai/{ch}/{idx}");
        assert_eq!(
            seed_from_str(&seed_in),
            reference_fnv1a_64(seed_in.as_bytes()),
            "seed_from_str FNV-1a parity mismatch on {label}"
        );
        hasher.write_u64(seed_from_str(&seed_in));
    }

    // 3e. Paired Trojan-Source sequences and 2/3/4-byte UTF-8 boundary probes.
    for &(seq_name, payload) in &TROJAN_SOURCE_SEQUENCES {
        assert!(parse_retry_after_at(payload, 1_700_000_000).is_none());
        let loc = format!("https://evil-{payload}.example.invalid/bin");
        let err = resolve_and_validate_redirect(origin, &loc).unwrap_err();
        verify_installer_error(
            &format!("redirect(trojan:{seq_name})"),
            &err,
            &[payload],
            &mut hasher,
        );
        assert_eq!(
            seed_from_str(payload),
            reference_fnv1a_64(payload.as_bytes())
        );
    }

    for &(ch, width, label) in &MULTIBYTE_PROBES {
        for &offset in &[0usize, 1, 2, 3, 15, 63, 64] {
            let host_probe = build_boundary_probe(offset, ch, width);
            let loc = format!("https://{host_probe}.example.invalid/bin");
            let reason = validate_redirect_target(origin, &loc)
                .expect_err("non-ASCII host must fail redirect validation");
            verify_debug_write(
                &format!("RedirectRejectReason(mb:{label}:{offset})"),
                &reason,
                &[],
                &mut hasher,
            );
            assert_eq!(
                seed_from_str(&host_probe),
                reference_fnv1a_64(host_probe.as_bytes())
            );
        }
    }

    hasher.finish()
}

#[test]
fn installer_net_redirect_retry_and_release_84_scalar_utf8_matrix() {
    let pass1 = run_installer_net_matrix_pass();
    let pass2 = run_installer_net_matrix_pass();
    assert_eq!(
        pass1, pass2,
        "installer net matrix must be bit-exact across 2 passes"
    );
}

// ---------------------------------------------------------------------------
// 4. hexu-network (84 scalars + Trojan + UTF-8 host-key isolation & pacing)
// ---------------------------------------------------------------------------

fn run_hexu_network_matrix_pass() -> u64 {
    let corpus = all_84_hostile_scalars();
    let mut hasher = Fnv1a64::new();

    let pacer_cfg = BurstPacerConfig::new(2, 20).with_jitter_bps(2_500);
    verify_debug_write("BurstPacerConfig", &pacer_cfg, &[], &mut hasher);
    let mut pacer = ConnectBurstPacer::with_start_ms_and_seed(pacer_cfg, 1_000, 0x5610_CAFE_0001);

    let policy = BackoffPolicy {
        initial_delay: MIN_BACKOFF_DELAY,
        max_delay: Duration::from_secs(2),
        max_attempts: Some(3),
        jitter_ratio_bps: 2_500,
    };
    verify_debug_write("BackoffPolicy", &policy, &[], &mut hasher);

    for (idx, &(ch, ref label)) in corpus.iter().enumerate() {
        let host_key = format!("host-{idx:02}-{ch}.example.invalid");
        let needles = [host_key.as_str()];

        // Deterministic pacing across hostile host keys; PacerSnapshot & PaceDecision stay clean.
        let now_ms = 1_000u64 + (idx as u64) * 25;
        let target_hash = ConnectBurstPacer::hash_target(&host_key);
        assert_eq!(target_hash, reference_fnv1a_64(host_key.as_bytes()));

        let d1: PaceDecision = pacer.try_acquire_host(now_ms, &host_key);
        let d2: PaceDecision = pacer.try_acquire_for(now_ms, target_hash);
        let d3: PaceDecision = pacer.try_acquire_host(now_ms, &host_key);
        verify_debug_write(
            &format!("PaceDecision1({label})"),
            &d1,
            &needles,
            &mut hasher,
        );
        verify_debug_write(
            &format!("PaceDecision2({label})"),
            &d2,
            &needles,
            &mut hasher,
        );
        verify_debug_write(
            &format!("PaceDecision3({label})"),
            &d3,
            &needles,
            &mut hasher,
        );

        let snap: PacerSnapshot = pacer.snapshot(now_ms);
        verify_debug_write(
            &format!("PacerSnapshot({label})"),
            &snap,
            &needles,
            &mut hasher,
        );
        verify_debug_write(
            &format!("ConnectBurstPacer({label})"),
            &pacer,
            &needles,
            &mut hasher,
        );

        // BackoffPolicy + RetryState + RetryError with FNV-1a seed from hostile host key.
        let mut state = RetryState::new(policy, target_hash);
        while let Some(delay) = state.next_delay() {
            assert!(delay >= MIN_BACKOFF_DELAY);
            hasher.write_u64(delay.as_nanos() as u64);
        }
        verify_debug_write(
            &format!("RetryState({label})"),
            &state,
            &needles,
            &mut hasher,
        );

        // Exhaustion & cancellation RetryError must never leak raw host_key or hostile scalars.
        let exhausted: RetryError<RedactedNetError> = block_on_ready(retry_with_backoff(
            policy,
            target_hash,
            pending::<()>(),
            |_| ready(()),
            |_: &RedactedNetError| true,
            |attempt| {
                ready(Err::<(), _>(RedactedNetError {
                    attempt,
                    cause: RedactedNetCause {
                        host_hash: target_hash,
                        code: 503,
                    },
                }))
            },
        ))
        .unwrap_err();
        verify_debug_write(
            &format!("RetryError::Exhausted({label})"),
            &exhausted,
            &needles,
            &mut hasher,
        );
        if let RetryError::Exhausted { last_error, .. } = &exhausted {
            verify_error_chain(
                &format!("RetryError::Exhausted::inner({label})"),
                last_error,
                &needles,
                &mut hasher,
            );
        }

        let cancelled: RetryError<RedactedNetError> = block_on_ready(retry_with_backoff(
            policy,
            target_hash,
            ready(()),
            |_| pending::<()>(),
            |_: &RedactedNetError| true,
            |attempt| {
                ready(Err::<(), _>(RedactedNetError {
                    attempt,
                    cause: RedactedNetCause {
                        host_hash: target_hash,
                        code: 504,
                    },
                }))
            },
        ))
        .unwrap_err();
        verify_debug_write(
            &format!("RetryError::Cancelled({label})"),
            &cancelled,
            &needles,
            &mut hasher,
        );
    }

    // Trojan-Source sequences and 2/3/4-byte UTF-8 boundary keys stay cleanly isolated.
    for (idx, &(seq_name, payload)) in TROJAN_SOURCE_SEQUENCES.iter().enumerate() {
        let now_ms = 5_000u64 + (idx as u64) * 50;
        let dec = pacer.try_acquire_host(now_ms, payload);
        verify_debug_write(
            &format!("PaceDecision(trojan:{seq_name})"),
            &dec,
            &[payload],
            &mut hasher,
        );
    }
    for (pidx, &(ch, width, label)) in MULTIBYTE_PROBES.iter().enumerate() {
        for &offset in &[0usize, 1, 2, 3, 31, 63, 64] {
            let key = build_boundary_probe(offset, ch, width);
            let now_ms = 10_000u64 + ((pidx * 10 + offset) as u64);
            let dec = pacer.try_acquire_host(now_ms, &key);
            verify_debug_write(
                &format!("PaceDecision(mb:{label}:{offset})"),
                &dec,
                &[],
                &mut hasher,
            );
        }
    }

    const {
        assert!(FAIR_TARGET_SLOTS > 0);
    }
    hasher.write_usize(FAIR_TARGET_SLOTS);
    hasher.finish()
}

#[test]
fn hexu_network_84_scalar_and_utf8_boundary_matrix() {
    let pass1 = run_hexu_network_matrix_pass();
    let pass2 = run_hexu_network_matrix_pass();
    assert_eq!(
        pass1, pass2,
        "hexu-network matrix must be bit-exact across 2 passes"
    );
}

// ---------------------------------------------------------------------------
// 5. hexu-home-api + hexu-paseo-home-plugin
// ---------------------------------------------------------------------------

fn expected_home_env(raw: &str) -> Result<&str, HomeEnvErrorKind> {
    let has_nul = raw.as_bytes().contains(&0);
    let has_ctrl = raw
        .chars()
        .any(|c| home_env_policy::is_forbidden_env_scalar(c as u32));
    let trimmed = raw.trim();
    if has_nul {
        Err(HomeEnvErrorKind::ContainsNul)
    } else if has_ctrl {
        Err(HomeEnvErrorKind::ContainsControlChar)
    } else if trimmed.is_empty() {
        Err(HomeEnvErrorKind::Empty)
    } else {
        Ok(trimmed)
    }
}

fn run_home_matrix_pass() -> u64 {
    let corpus = all_84_hostile_scalars();
    let mut hasher = Fnv1a64::new();

    for &(ch, _) in &corpus {
        let cp = ch as u32;
        let expected = cp <= 0x1F || (0x7F..=0x9F).contains(&cp);
        assert_eq!(home_env_policy::is_forbidden_env_scalar(cp), expected);
        hasher.write_u32(cp);
        hasher.write_bool(expected);
    }

    for (idx, &(ch, ref label)) in corpus.iter().enumerate() {
        let raw = format!("/srv/state/w5inst{idx:02}{ch}seg");
        let needles = [raw.as_str()];

        let expected = expected_home_env(&raw);
        assert_eq!(sanitize_env_value(&raw), expected);
        assert_eq!(contains_nul_byte(&raw), raw.as_bytes().contains(&0));
        assert_eq!(
            contains_control_char(&raw),
            raw.chars()
                .any(|c| home_env_policy::is_forbidden_env_scalar(c as u32))
        );

        let opt = sanitize_optional_env_value(Some(&raw));
        match expected {
            Ok(clean) => assert_eq!(opt, Ok(Some(clean))),
            Err(HomeEnvErrorKind::Empty) => assert_eq!(opt, Ok(None)),
            Err(k) => assert_eq!(opt, Err(k)),
        }

        let res = resolve_home_env(
            Some(&raw),
            Some("/srv/fallback/paseo"),
            Some("/srv/fallback/u"),
        );
        let env_diag = HomeEnvDiagnostic::evaluate(
            Some(&raw),
            Some("/srv/fallback/paseo"),
            Some("/srv/fallback/u"),
        );
        verify_display_debug_write(
            &format!("HomeEnvDiagnostic({label})"),
            &env_diag,
            &needles,
            &mut hasher,
        );

        match expected {
            Ok(clean) => {
                let sanitized: SanitizedHomeEnv<'_> = res.expect("valid non-ctrl env");
                assert_eq!(sanitized.source(), HomeEnvSource::HexuHome);
                assert_eq!(sanitized.value(), clean);
                assert!(sanitized.to_string().contains(REDACTED_HOME_VALUE));
                verify_display_debug_write(
                    &format!("SanitizedHomeEnv({label})"),
                    &sanitized,
                    &needles,
                    &mut hasher,
                );
            }
            Err(HomeEnvErrorKind::Empty) => {
                let sanitized = res.expect("blank HEXU_HOME falls back");
                assert_eq!(sanitized.source(), HomeEnvSource::PaseoHome);
            }
            Err(kind) => {
                let err: HomeEnvError = res.expect_err("poisoned HEXU_HOME must fail closed");
                assert_eq!(err.variable(), HomeEnvVar::HexuHome);
                assert_eq!(err.kind(), kind);
                verify_error_chain(
                    &format!("HomeEnvError({label})"),
                    &err,
                    &needles,
                    &mut hasher,
                );
            }
        }

        let env_struct = HexuHomeEnv {
            platform: HomePlatform::Unix,
            user_home: "/srv/fallback/u",
            cwd: "/srv/work",
            cli_home: Some(&raw),
            hexu_home: Some(&raw),
            paseo_home: Some("/srv/fallback/paseo"),
        };
        let src: HexuHomeSource =
            PaseoHomePlugin.resolve_source(env_struct.cli_home, env_struct.hexu_home);
        verify_display_debug_write(
            &format!("HexuHomeSource({label})"),
            &src,
            &needles,
            &mut hasher,
        );
        let hp = HomeProbe {
            server_paseo_present: (idx % 2) == 0,
            legacy_paseo_present: true,
            ..HomeProbe::default()
        };
        let cp = ConflictProbe {
            needs_alias_link: (idx % 3) == 0,
            ..ConflictProbe::default()
        };
        let res_diag: HomeResolutionDiagnostic = env_struct.diagnose_resolution(hp, cp);
        verify_display_debug_write(
            &format!("HomeResolutionDiagnostic({label})"),
            &res_diag,
            &needles,
            &mut hasher,
        );

        let sel = PaseoHomePlugin.resolve(hp);
        let pre = PaseoHomePlugin.preflight(cp);
        verify_display_debug_write(&format!("HomeSelection({label})"), &sel, &[], &mut hasher);
        verify_display_debug_write(&format!("PreflightStatus({label})"), &pre, &[], &mut hasher);

        let win_dir = format!(r"C:\Hexu\w5{idx:02}{ch}\bin");
        let nb = non_blank(Some(&win_dir));
        assert_eq!(nb.is_some(), !win_dir.as_bytes().contains(&0));
        let verbatim = format!(r"\\?\{win_dir}");
        let stripped = strip_verbatim_prefix(&verbatim);
        let norm = normalize_windows_path(&win_dir);
        let eq_same = same_windows_path(&win_dir, &norm);
        let fmt_entry = format_windows_path_entry(&win_dir);
        let key_entry = normalize_windows_path_key(&win_dir);
        let merged = merge_windows_path(r"C:\Windows\System32", &win_dir);
        let junction = build_junction_reparse_buffer(&win_dir);
        if ch == '\0' {
            assert!(merged.is_none());
            let jerr = junction.as_ref().expect_err("NUL must fail junction");
            verify_error_chain("build_junction_reparse_buffer(nul)", jerr, &[], &mut hasher);
        }
        hasher.write_bool(nb.is_some());
        hasher.write_usize(stripped.len());
        hasher.write_bool(eq_same);
        hasher.write_usize(fmt_entry.len());
        hasher.write_usize(key_entry.len());
        hasher.write_bool(merged.is_some());
        hasher.write_bool(junction.is_ok());
    }

    for &neighbor in &BIDI_BOUNDARY_NEIGHBORS {
        let s = format!("/srv/neighbor/{neighbor}");
        let env_diag = HomeEnvDiagnostic::evaluate(Some(&s), None, Some("/srv/h"));
        verify_display_debug_write("HomeEnvDiagnostic(neighbor)", &env_diag, &[], &mut hasher);
    }

    for &(seq_name, payload) in &TROJAN_SOURCE_SEQUENCES {
        let env_diag = HomeEnvDiagnostic::evaluate(Some(payload), Some("/srv/p"), Some("/srv/h"));
        verify_display_debug_write(
            &format!("HomeEnvDiagnostic(trojan:{seq_name})"),
            &env_diag,
            &[payload],
            &mut hasher,
        );
    }

    assert!(!home_paths_policy::is_valid_env_value_flags(true, true));
    hasher.finish()
}

#[test]
fn home_api_and_paseo_home_plugin_84_scalar_and_utf8_boundary_matrix() {
    let pass1 = run_home_matrix_pass();
    let pass2 = run_home_matrix_pass();
    assert_eq!(
        pass1, pass2,
        "home matrix must be bit-exact across 2 passes"
    );
}

// ---------------------------------------------------------------------------
// 6. hexu-plugin-api
// ---------------------------------------------------------------------------

fn run_plugin_api_matrix_pass() -> u64 {
    let corpus = all_84_hostile_scalars();
    let mut hasher = Fnv1a64::new();

    for (idx, &(ch, ref label)) in corpus.iter().enumerate() {
        let bad_id = format!("inst{idx:02}{ch}tail");
        let bad_svc = format!("svc{idx:02}{ch}name");
        let bad_res = format!("res{idx:02}{ch}lock");
        let needles = [bad_id.as_str(), bad_svc.as_str(), bad_res.as_str()];

        let expected_valid = !bad_id.is_empty()
            && bad_id.bytes().all(lease_policy::is_valid_name_byte)
            && bad_id.trim() == bad_id
            && !bad_id.chars().any(char::is_control);
        assert_eq!(
            is_valid_name(&bad_id),
            expected_valid,
            "is_valid_name parity mismatch for {label} (U+{:04X})",
            ch as u32
        );
        if (ch as u32) <= 0x1F || (0x7F..=0x9F).contains(&(ch as u32)) {
            assert!(
                !is_valid_name(&bad_id),
                "is_valid_name MUST reject control scalar {label} (U+{:04X})",
                ch as u32
            );
        }

        let dep = Deployment {
            instances: vec![Instance {
                id: bad_id.clone(),
                plugin: bad_id.clone(),
                provides: BTreeMap::from([(bad_svc.clone(), v(1))]),
                needs: BTreeMap::new(),
            }],
            pins: BTreeSet::from([bad_id.clone()]),
        };
        match dep.resolve() {
            Ok(plan) => {
                assert!(expected_valid);
                verify_display_debug_write(&format!("Plan({label})"), &plan, &needles, &mut hasher);
                let mut reg: Registry<usize> =
                    plan.start(|_, _| Ok::<usize, io::Error>(idx)).unwrap();
                verify_display_debug_write(
                    &format!("Registry({label})"),
                    &reg,
                    &needles,
                    &mut hasher,
                );
                let disp: LookupDisposition = reg.diagnose_service(&bad_id, &bad_svc);
                verify_display_debug_write(
                    &format!("LookupDisposition({label})"),
                    &disp,
                    &needles,
                    &mut hasher,
                );
                let mut lease = reg.acquire(&bad_id, &bad_res).unwrap();
                verify_display_debug_write(
                    &format!("Lease({label})"),
                    &lease,
                    &needles,
                    &mut hasher,
                );
                let dup_err: LeaseError = reg.acquire(&bad_id, &bad_res).unwrap_err();
                verify_error_chain(
                    &format!("LeaseError::Dup({label})"),
                    &dup_err,
                    &needles,
                    &mut hasher,
                );
                reg.release(&mut lease).unwrap();
            }
            Err(plan_err) => {
                assert!(!expected_valid);
                let res_diag: ResolutionDiagnostic = plan_err.diagnostic();
                verify_error_chain(
                    &format!("PlanError({label})"),
                    &plan_err,
                    &needles,
                    &mut hasher,
                );
                verify_display_debug_write(
                    &format!("ResolutionDiagnostic({label})"),
                    &res_diag,
                    &needles,
                    &mut hasher,
                );
            }
        }

        let explicit_plan_err = PlanError::InvalidName(bad_id.clone());
        verify_error_chain(
            &format!("PlanError::Explicit({label})"),
            &explicit_plan_err,
            &needles,
            &mut hasher,
        );

        let bad_pkg = json!({ "name": bad_id });
        let bad_manifest = json!({
            "wasm": { "abi": 1, "ui": format!("../{bad_id}.wasm") }
        });
        let merr: ManifestError =
            adapters::discover(&bad_manifest, &bad_pkg, &[&bad_id]).unwrap_err();
        verify_error_chain(
            &format!("ManifestError({label})"),
            &merr,
            &needles,
            &mut hasher,
        );
    }

    for (idx, &static_name) in STATIC_HOSTILE_NAMES.iter().enumerate() {
        let needles = [static_name];
        let contract: Contract<dyn DummyContractSvc> = Contract::new(static_name, 1);
        verify_display_debug_write("Contract", &contract, &needles, &mut hasher);
        assert!(contract.to_string().contains(PLUGIN_REDACTED));

        let mut exports = Exports::default();
        let cdiag: ContractDiagnostic = exports.diagnose(&contract);
        verify_display_debug_write("ContractDiagnostic", &cdiag, &needles, &mut hasher);
        if let Err(err) =
            exports.provide(Contract::new(static_name, 0), Arc::new(DummyContractImpl))
        {
            verify_error_chain("Exports::provide(v0)", &err, &needles, &mut hasher);
        }

        let mut catalog = Catalog::default();
        match catalog.register(FailingHostPlugin {
            plugin_id: static_name,
            err_msg: format!("mount boom {static_name}"),
        }) {
            Ok(()) => {
                let err: HostError = catalog
                    .start(Deployment {
                        instances: vec![Instance {
                            id: format!("inst-{idx}"),
                            plugin: static_name.into(),
                            provides: BTreeMap::new(),
                            needs: BTreeMap::new(),
                        }],
                        pins: BTreeSet::new(),
                    })
                    .unwrap_err();
                let hdiag: HostErrorDiagnostic = err.diagnostic();
                verify_error_chain("HostError(static)", &err, &needles, &mut hasher);
                verify_display_debug_write(
                    "HostErrorDiagnostic(static)",
                    &hdiag,
                    &needles,
                    &mut hasher,
                );
            }
            Err(err) => {
                verify_error_chain("Catalog::register(static)", &err, &needles, &mut hasher);
            }
        }
    }

    for (idx, &(seq_name, payload)) in TROJAN_SOURCE_SEQUENCES.iter().enumerate() {
        let needles = [payload];
        let make_dep = || Deployment {
            instances: vec![Instance {
                id: format!("prov-{idx}"),
                plugin: "fail-plug".into(),
                provides: BTreeMap::from([("svc.beta".into(), v(1))]),
                needs: BTreeMap::new(),
            }],
            pins: BTreeSet::from([format!("prov-{idx}")]),
        };
        let start_err: StartError<io::Error> = make_dep()
            .resolve()
            .unwrap()
            .start::<(), io::Error>(|_, _| Err(io::Error::other(payload)))
            .unwrap_err();
        verify_error_chain(
            &format!("StartError(trojan:{seq_name})"),
            &start_err,
            &needles,
            &mut hasher,
        );

        let mut reg: Registry<usize> = make_dep()
            .resolve()
            .unwrap()
            .start(|_, _| Ok::<usize, io::Error>(idx))
            .unwrap();
        let mut lease = reg.acquire(&format!("prov-{idx}"), "valid-res").unwrap();
        let sum: BlockerSummary = reg.blocker_summary(&format!("prov-{idx}"));
        verify_display_debug_write("BlockerSummary", &sum, &needles, &mut hasher);
        for b in reg.blockers(&format!("prov-{idx}")) {
            let _: Blocker<'_> = b;
            verify_display_debug_write("Blocker", &b, &needles, &mut hasher);
        }
        reg.release(&mut lease).unwrap();
    }

    for &(ch, width, label) in &MULTIBYTE_PROBES {
        for &offset in &[0usize, 1, 2, 3, 31, 63, 64] {
            let probe = build_boundary_probe(offset, ch, width);
            let valid = is_valid_name(&probe);
            if ch.is_control() {
                assert!(
                    !valid,
                    "control multi-byte probe {label} at offset {offset} must fail is_valid_name"
                );
            }
            let err = PlanError::InvalidName(probe.clone());
            verify_error_chain(
                &format!("PlanError(mb:{label}:{offset})"),
                &err,
                &[],
                &mut hasher,
            );
            hasher.write_usize(probe.len());
            hasher.write_bool(valid);
        }
    }

    assert_eq!(
        lease_policy::lease_release_disposition(true, true, true, true),
        lease_policy::LEASE_RELEASE_OK
    );
    assert!(!lease_policy::is_valid_name_byte(0x00));
    assert!(!lease_policy::is_valid_name_byte(0x7F));
    hasher.finish()
}

#[test]
fn plugin_api_84_scalar_and_utf8_boundary_matrix() {
    let pass1 = run_plugin_api_matrix_pass();
    let pass2 = run_plugin_api_matrix_pass();
    assert_eq!(
        pass1, pass2,
        "plugin-api matrix must be bit-exact across 2 passes"
    );
}

// ---------------------------------------------------------------------------
// 7. hexu-updates-selection-* + hexu-updates-replacement-*
// ---------------------------------------------------------------------------

fn run_updates_matrix_pass() -> u64 {
    let corpus = all_84_hostile_scalars();
    let mut hasher = Fnv1a64::new();

    let components = [
        ReleaseComponent::Cli,
        ReleaseComponent::Ui,
        ReleaseComponent::Server,
        ReleaseComponent::Packages,
        ReleaseComponent::Installer,
        ReleaseComponent::Any,
    ];

    for (idx, &(ch, ref label)) in corpus.iter().enumerate() {
        let hostile_tag = format!("hexu-installer-v1.0.0{ch}");
        assert!(!is_safe_tag(&hostile_tag));
        assert!(compare_release_tags(&hostile_tag, "hexu-installer-v1.0.0").is_none());
        assert!(compare_release_rank(&hostile_tag, "hexu-installer-v1.0.0").is_none());

        let cand = ReleaseCandidate {
            tag: &hostile_tag,
            draft: false,
            prerelease: false,
            has_required_asset: true,
        };
        for component in components {
            let reason: TagRejectionReason =
                inspect_tag_for_component(&hostile_tag, component).expect_err("hostile tag");
            verify_display_debug_write(
                &format!("TagRejectionReason({label})"),
                &reason,
                &[hostile_tag.as_str()],
                &mut hasher,
            );
            let cand_reason =
                inspect_candidate_for_component(cand, ReleaseChannel::Stable, component)
                    .expect_err("hostile candidate");
            verify_display_debug_write(
                &format!("TagRejectionReason(cand:{label})"),
                &cand_reason,
                &[hostile_tag.as_str()],
                &mut hasher,
            );
        }

        let valid_tag = format!("hexu-installer-v1.0.{}", (idx % 30) + 1);
        let cands = [
            cand,
            ReleaseCandidate {
                tag: &valid_tag,
                draft: false,
                prerelease: false,
                has_required_asset: true,
            },
        ];
        let picked = UpdatesSelectionPlugin.select_release_for_component(
            &cands,
            ReleaseChannel::Stable,
            ReleaseComponent::Installer,
        );
        assert_eq!(picked, Some(valid_tag.as_str()));
        let (_, summary): (Option<&str>, ReleaseSelectionSummary) =
            select_component_release_with_summary(
                &cands,
                ReleaseChannel::Stable,
                ReleaseComponent::Installer,
            );
        assert_eq!(
            summary,
            summarize_component_selection(
                &cands,
                ReleaseChannel::Stable,
                ReleaseComponent::Installer,
            )
        );
        assert!(summary.counts_consistent());
        verify_display_debug_write(
            &format!("ReleaseSelectionSummary({label})"),
            &summary,
            &[hostile_tag.as_str()],
            &mut hasher,
        );

        let feed: PackageFeed =
            UpdatesSelectionPlugin.package_feed(&format!("hexu-ui-linux-x64.AppImage{ch}"));
        let action: NextAssetAction =
            resolve_next_asset_action(feed, AssetLookupOutcome::IntegrityError);
        verify_debug_write("PackageFeed", &feed, &[], &mut hasher);
        verify_debug_write("NextAssetAction", &action, &[], &mut hasher);

        let posix_res = validate_staging_pair(
            &format!("/opt/hexu/bin/hexu{ch}"),
            &format!("/opt/hexu/bin/.hexu{ch}.stage"),
            ReplacementPlatform::Posix,
        );
        if (ch as u32) <= 0x1F || ch == '\x7F' {
            assert_eq!(posix_res, Err(StagingPathError::ControlCharacter));
        }

        let forced_err: StagingPathError = validate_staging_pair(
            &format!("/opt/{ch}/../hexu"),
            &format!("/tmp/{ch}/.stage"),
            ReplacementPlatform::Posix,
        )
        .unwrap_err();
        verify_display_debug_write(
            &format!("StagingPathError({label})"),
            &forced_err,
            &[],
            &mut hasher,
        );

        assert!(
            parse_backup_slot_name(
                "hexu",
                &format!(".hexu.{ch}0.old"),
                ReplacementPlatform::Posix
            )
            .is_none()
        );

        let retry: RetryDecision = UpdatesReplacementPlugin
            .retry_decision(WIN_ERROR_SHARING_VIOLATION, RETRY_DEADLINE_MS - 1);
        let state: ReplacementState = UpdatesReplacementPlugin
            .transition(ReplacementState::Start, ReplacementEvent::SlotAllocated);
        let effect: StepEffect = UpdatesReplacementPlugin.effect(state);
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
        let diag = ReplacementDiagnostic {
            platform: ReplacementPlatform::Posix,
            state,
            effect,
            allocated_slot: slot,
            retry_decision: Some(retry),
            staging_error: Some(forced_err),
            posix_fallback: Some(fallback),
        };
        verify_display_debug_write(
            &format!("ReplacementDiagnostic({label})"),
            &diag,
            &[],
            &mut hasher,
        );
        verify_debug_write("RollbackDisposition", &rollback, &[], &mut hasher);

        let owner_id = reference_fnv1a_64(hostile_tag.as_bytes()).max(1);
        let old_owner_id = if owner_id == 1 { 2 } else { 1 };
        let cas_ver = (idx as u64) + 2;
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
        verify_display_debug_write("HandoverPhase", &fsm.phase(), &[], &mut hasher);
        verify_display_debug_write("DurableOwnerResolution", &res, &[], &mut hasher);
        verify_display_debug_write("DurableOwnerResolution(raw_old)", &raw_old_res, &[], &mut hasher);
        verify_display_debug_write("DurableRecordStatus", &aborted.status, &[], &mut hasher);
        verify_debug_write("TaggedOwnerEvidence", &aborted, &[], &mut hasher);
        verify_display_debug_write("DurableOwnerResolution(aborted)", &aborted_res, &[], &mut hasher);
        verify_display_debug_write("DurableCommitOutcome", &outcome, &[], &mut hasher);
        verify_debug_write("FencedHandoverState", &fsm, &[], &mut hasher);
    }

    let ok_insp: TagInspection =
        inspect_tag_for_component("hexu-installer-v1.0.6", ReleaseComponent::Installer)
            .expect("valid installer tag");
    verify_debug_write("TagInspection(ok)", &ok_insp, &[], &mut hasher);

    assert!(!is_valid_numbered_backup_slot(
        BackupSlot::Numbered(0),
        DEFAULT_NUMBERED_SLOT_COUNT
    ));
    assert!(is_valid_numbered_backup_slot(
        BackupSlot::Numbered(1),
        DEFAULT_NUMBERED_SLOT_COUNT
    ));
    assert!(!sel_diag::is_safe_tag_byte(0x00));
    assert!(sel_comp_policy::component_matches_track(
        sel_comp_policy::TRACK_INSTALLER,
        sel_comp_policy::TRACK_INSTALLER
    ));
    assert_eq!(
        staging_policy::rollback_disposition_code(false, true, true, false),
        staging_policy::ROLLBACK_RESTORE_BACKUP
    );
    assert_eq!(
        staging_policy::rollback_disposition_code(true, false, true, false),
        staging_policy::ROLLBACK_CLEANUP_STAGED
    );
    hasher.finish()
}

#[test]
fn updates_selection_and_replacement_84_scalar_and_utf8_boundary_matrix() {
    let pass1 = run_updates_matrix_pass();
    let pass2 = run_updates_matrix_pass();
    assert_eq!(
        pass1, pass2,
        "updates matrix must be bit-exact across 2 passes"
    );
}

// ---------------------------------------------------------------------------
// 8. hexu-installer binary error surface across BiDi, Trojan-Source & UTF-8
// ---------------------------------------------------------------------------

fn run_installer_binary_matrix_pass(tmp_root: &Path) -> u64 {
    let mut hasher = Fnv1a64::new();

    let mut cases: Vec<(String, String, String)> = Vec::new();
    for &(ch, label) in &BIDI_SCALARS {
        let raw = format!("w5b{ch}tok");
        cases.push((
            format!("bidi_raw_{label}"),
            format!(
                "--bogus=https://u:{raw}@objects.githubusercontent.com/bin?token={raw}#f={raw}"
            ),
            raw,
        ));
    }
    for &(ch, label) in &FORMAT_AND_SEPARATOR_SCALARS {
        let raw = format!("w5f{ch}tok");
        cases.push((
            format!("fmt_raw_{label}"),
            format!(
                "--bogus=https://u:{raw}@objects.githubusercontent.com/bin?token={raw}#f={raw}"
            ),
            raw,
        ));
    }
    for &(seq_name, payload) in &TROJAN_SOURCE_SEQUENCES {
        let enc = percent_encode_component(payload);
        cases.push((
            format!("trojan_{seq_name}"),
            format!(
                "--bogus=https://u:{enc}@objects.githubusercontent.com/bin?token={enc}#offer={enc}"
            ),
            enc,
        ));
    }
    for &(ch, _width, label) in &MULTIBYTE_PROBES {
        let raw = format!("mb{ch}end");
        let enc = percent_encode_component(&raw);
        cases.push((
            format!("mb_{label}"),
            format!(
                "--bogus=https://u:{enc}@objects.githubusercontent.com/bin?token={enc}#offer={enc}"
            ),
            enc,
        ));
    }

    for (case_id, bad_flag, needle) in &cases {
        let output = Command::new(INSTALLER_BIN)
            .arg(bad_flag)
            .stdin(Stdio::null())
            .env("HEXU_GITHUB", "http://127.0.0.1:9")
            .env("HEXU_PREFIX", tmp_root.join("prefix"))
            .env("HOME", tmp_root)
            .env("USERPROFILE", tmp_root)
            .env("PASEO_HOME", tmp_root.join("paseo-home"))
            .env("HEXU_HOME", tmp_root.join("hexu-home"))
            .env("HEXU_INSTALLER_NO_SYSTEM", "1")
            .output()
            .expect("run hexu-installer binary");

        assert_eq!(output.status.code(), Some(2), "case {case_id}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_clean_output(
            &format!("hexu-installer::stdout({case_id})"),
            &stdout,
            &[needle.as_str()],
            true,
            &mut hasher,
        );
        assert_clean_output(
            &format!("hexu-installer::stderr({case_id})"),
            &stderr,
            &[needle.as_str()],
            true,
            &mut hasher,
        );
        assert!(
            stderr.contains("unknown option:"),
            "case {case_id}: unexpected stderr {stderr:?}"
        );
    }

    hasher.finish()
}

#[test]
fn installer_binary_unicode_bidi_and_control_error_surfaces_fail_closed() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let pass1 = run_installer_binary_matrix_pass(tmp.path());
    let pass2 = run_installer_binary_matrix_pass(tmp.path());
    assert_eq!(
        pass1, pass2,
        "hexu-installer binary matrix must be bit-exact across 2 passes"
    );
}
