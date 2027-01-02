#![forbid(unsafe_code)]
//! Wave 5 deterministic 128-seed SplitMix64 adversarial & secret-canary soak DST
//! for `hexu-installer` and every locked `hexu-*` crate in `hexu/installer/Cargo.toml`.
//!
//! Covers:
//! - `hexu-paseo-home-plugin` (`paths_policy::*`, `resolve_hexu_layout`, `resolve_layout`,
//!   `merge_windows_path`, `same_windows_path`, `normalize_path`, `is_path_prefix`,
//!   `build_junction_reparse_buffer`, UNC/verbatim/traversal/UTF-8 multi-byte boundaries)
//!   and `hexu-home-api` (`env_policy::*`, `resolve_home_env`, `HomeEnvDiagnostic`,
//!   `HomeResolutionDiagnostic`),
//! - `hexu-network` (`policy::*`, `pacer_policy::*`, `BackoffPolicy`, `RetryState`,
//!   `ConnectBurstPacer` backward clock skew & `u64::MAX` saturation) and
//!   `hexu-installer::net` (`parse_retry_after_at`, `clamp_retry_delay`,
//!   `run_retry_schedule_with`, `validate_redirect_target`),
//! - `hexu-updates-selection-plugin` (`component_policy::*`, `UpdatesSelectionPlugin`) and
//!   `hexu-updates-selection-api` (`diagnostic_policy::*`, adversarial semver/tag/prerelease
//!   mixes, permutation invariance, count conservation),
//! - `hexu-updates-replacement-plugin` (`staging_policy::*`, `validate_staging_pair`,
//!   `parse_backup_slot_name`, `plan_posix_rename_fallback`, `classify_rollback_disposition`,
//!   `is_valid_numbered_backup_slot`, `safe_rollback_state`) and
//!   `hexu-updates-replacement-api` (`UpdatesReplacementService`, backup slot / rollback
//!   transitions, `FencedHandoverState` CAS-conflict & abort-fence invariants),
//! - `hexu-plugin-api` (`lease_policy::*`, `is_valid_name`, `Contract`, `ContractDiagnostic`,
//!   `Blocker`, `BlockerSummary`, `surfaces::visible`),
//! - `hexu-installer` (`init_core_services`, `Args::parse`, `InstallerError`, `StagingDir`,
//!   `redact_secrets`, `sanitize_url_for_error`),
//! - Zero secret-canary leakage across every `Display`/`Debug` diagnostic surface and
//!   bit-exact FNV-1a replay determinism across two passes.

use hexu_home_api::{
    ConflictProbe, HEXU_HOME, HexuHomeEnv, HexuHomeService, HexuHomeSource, HomeEnvDiagnostic,
    HomeEnvErrorKind, HomeEnvSource, HomePlatform, HomeProbe, HomeResolutionDiagnostic,
    PaseoHomeService, PreflightStatus, REDACTED_HOME_VALUE, env_policy as home_env_policy,
    resolve_home_env, sanitize_env_value,
};
use hexu_installer::{
    Args,
    backoff::{BackoffPolicy, MIN_BACKOFF_DELAY, RetryState, seed_from_str},
    fs_ops::{
        InstallerError, MAX_EXTRACT_DEPTH, REDACTED as INSTALLER_REDACTED, StagingDir,
        cleanup_stale_staging_dirs, has_secret_pattern, is_safe_archive_entry_path, redact_secrets,
        sanitize_url_for_error, validate_archive_entry_path, verify_staging_tree,
    },
    init_core_services,
    net::{
        AttemptOutcome, PACKAGES_REPO, RedirectRejectReason, RetryClass, UI_REPO,
        check_response_byte_limit, clamp_retry_delay, classify_http_status, parse_retry_after_at,
        resolve_and_validate_redirect, resolve_ui_latest_fallback, run_retry_schedule_with,
        select_daemon_from_list, select_from_list, select_ui_from_lists, validate_redirect_target,
    },
};
use hexu_network::{
    BurstPacerConfig, ConnectBurstPacer, PaceDecision, pacer_policy, policy as net_policy,
};
use hexu_paseo_home_plugin::{
    PaseoHomePlugin,
    paths::{
        build_junction_reparse_buffer, expand_and_resolve, is_path_prefix, merge_windows_path,
        non_blank, normalize_path, normalize_windows_path, resolve_hexu_layout, resolve_layout,
        resolve_paseo_default, same_path, same_windows_path, strip_verbatim_prefix,
    },
    paths_policy as home_paths_policy,
};
use hexu_plugin_api::{
    REDACTED as PLUGIN_REDACTED,
    host::{Contract, ContractDiagnostic, ContractDisposition},
    is_valid_name, lease_policy,
    lifecycle::{ActiveInstance, Blocker, blocker_summary, blockers},
    surfaces::{Contribution, Slot, visible},
};
use hexu_updates_replacement_api::{
    BackupCandidate, BackupSlot, RETRY_DEADLINE_MS, RETRY_INTERVAL_MS, ReplacementEvent,
    ReplacementState, RetryDecision, SlotProbe, UpdatesReplacementService, WIN_ERROR_ACCESS_DENIED,
    WIN_ERROR_LOCK_VIOLATION, WIN_ERROR_SHARING_VIOLATION,
    handover::{
        DurableCommitOutcome, DurableCommitReceipt, DurableOwnerRecord, DurableOwnerResolution,
        DurableRecordStatus, FencedHandoverState, HandoverPhase, TaggedOwnerEvidence,
    },
};
use hexu_updates_replacement_plugin::{
    PosixRenameError, RenameFallbackAction, ReplacementDiagnostic, ReplacementPlatform,
    RollbackDisposition, StagingPathError, UpdatesReplacementPlugin, classify_posix_errno,
    classify_rollback_disposition, is_valid_numbered_backup_slot, parse_backup_slot_name,
    plan_posix_rename_fallback, safe_rollback_state, staging_policy, validate_staging_pair,
};
use hexu_updates_selection_api::{
    AssetLookupOutcome, NextAssetAction, PackageFeed, ReleaseCandidate, ReleaseChannel,
    ReleaseComponent, UpdatesSelectionService, compare_release_rank, compare_release_tags,
    diagnostic_policy as sel_diag, inspect_candidate_for_component, inspect_tag_for_component,
    is_safe_tag, resolve_next_asset_action, select_component_release,
    select_component_release_with_summary,
};
use hexu_updates_selection_plugin::{UpdatesSelectionPlugin, component_policy as sel_comp_policy};
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::{Debug, Display},
    path::{Path, PathBuf},
    time::Duration,
};

const SOAK_SEEDS: u64 = 128;
const STATIC_CONTRACT_CANARY: &str = "canary.secret.contract.7f3a9d21";

#[derive(Clone, Copy)]
struct SplitMix64(u64);

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_bool(&mut self) -> bool {
        (self.next_u64() & 1) == 1
    }

    fn next_usize(&mut self, upper_exclusive: usize) -> usize {
        if upper_exclusive == 0 {
            0
        } else {
            (self.next_u64() as usize) % upper_exclusive
        }
    }

    fn choose<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.next_usize(items.len())]
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.next_usize(i + 1);
            items.swap(i, j);
        }
    }
}

struct Fnv1a64(u64);

impl Fnv1a64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;

    const fn new() -> Self {
        Self(Self::OFFSET_BASIS)
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(Self::PRIME);
        }
    }

    fn write_u8(&mut self, v: u8) {
        self.write_bytes(&[v]);
    }

    fn write_bool(&mut self, v: bool) {
        self.write_u8(u8::from(v));
    }

    fn write_u64(&mut self, v: u64) {
        self.write_bytes(&v.to_le_bytes());
    }

    fn write_str(&mut self, s: &str) {
        self.write_u64(s.len() as u64);
        self.write_bytes(s.as_bytes());
    }

    const fn finish(self) -> u64 {
        self.0
    }
}

struct SecretCanaries {
    token: String,
    password: String,
    query_sig: String,
    path_secret: String,
    lease_secret: String,
    tag_secret: String,
}

impl SecretCanaries {
    fn from_rng(rng: &mut SplitMix64, seed: u64) -> Self {
        Self {
            token: format!("ghp_CNRY{:016x}s{seed:03}", rng.next_u64()),
            password: format!("PWD_CNRY_{:016x}_{seed:03}", rng.next_u64()),
            query_sig: format!("QSIG_CNRY_{:016x}_{seed:03}", rng.next_u64()),
            path_secret: format!("PATH_CNRY_{:016x}_{seed:03}", rng.next_u64()),
            lease_secret: format!("LEASE_CNRY_{:016x}_{seed:03}", rng.next_u64()),
            tag_secret: format!("TAG_CNRY_{:016x}_{seed:03}", rng.next_u64()),
        }
    }

    fn all(&self) -> [&str; 6] {
        [
            self.token.as_str(),
            self.password.as_str(),
            self.query_sig.as_str(),
            self.path_secret.as_str(),
            self.lease_secret.as_str(),
            self.tag_secret.as_str(),
        ]
    }
}

fn assert_no_canary_in_text(surface: &str, text: &str, canaries: &SecretCanaries, seed: u64) {
    for needle in canaries.all() {
        assert!(
            !text.contains(needle),
            "seed={seed} secret canary leaked on {surface}: {text:?}"
        );
    }
    assert!(
        !text.contains(STATIC_CONTRACT_CANARY),
        "seed={seed} static contract canary leaked on {surface}: {text:?}"
    );
}

fn assert_surface_secret_free<T: Display + Debug>(
    surface: &str,
    value: &T,
    canaries: &SecretCanaries,
    seed: u64,
    hasher: &mut Fnv1a64,
) {
    let disp = format!("{value}");
    let dbg = format!("{value:?}");
    assert_no_canary_in_text(&format!("{surface}::Display"), &disp, canaries, seed);
    assert_no_canary_in_text(&format!("{surface}::Debug"), &dbg, canaries, seed);
    hasher.write_str(&disp);
    hasher.write_str(&dbg);
}

fn rel_json(tag: &str, draft: bool, prerelease: bool, assets: &[&str]) -> Json {
    json!({
        "tag_name": tag,
        "draft": draft,
        "prerelease": prerelease,
        "assets": assets.iter().map(|name| json!({ "name": name })).collect::<Vec<_>>(),
    })
}

fn run_paseo_home_soak_pass() -> u64 {
    let mut hasher = Fnv1a64::new();
    let plugin = PaseoHomePlugin;

    // Exhaustive scalar check on drive letter and policy gates.
    for b in 0u8..=u8::MAX {
        let ok = home_paths_policy::is_windows_drive_letter_byte(b);
        assert_eq!(ok, b.is_ascii_alphabetic());
        hasher.write_bool(ok);
    }
    for bits in 0u8..16 {
        let a = (bits & 1) != 0;
        let b = (bits & 2) != 0;
        let c = (bits & 4) != 0;
        let d = (bits & 8) != 0;
        assert_eq!(home_paths_policy::is_valid_env_value_flags(a, b), a && !b);
        assert_eq!(
            home_paths_policy::is_valid_windows_path_entry_flags(a, b, c),
            a && !b && !c
        );
        assert_eq!(
            home_paths_policy::is_valid_junction_target_flags(a, b, c, d),
            !a && !b && !c && d
        );
        hasher.write_u8(home_env_policy::env_value_disposition(a, b, c));
        hasher.write_u8(home_env_policy::select_home_source_code(a, b, c));
    }

    let utf8_segments = [
        "alpha",
        "café",
        "日本語",
        "🚀rocket",
        "dir with spaces",
        "a·b·c",
    ];
    let drive_letters = ['C', 'D', 'e', 'Z'];

    for seed in 0..SOAK_SEEDS {
        let mut rng = SplitMix64::new(0x5041_5345_4F00_0000 ^ seed.wrapping_mul(0x9e37_79b9));
        let canaries = SecretCanaries::from_rng(&mut rng, seed);
        let seg = *rng.choose(&utf8_segments);
        let drive = *rng.choose(&drive_letters);
        let platform = if rng.next_bool() {
            HomePlatform::Windows
        } else {
            HomePlatform::Unix
        };

        // 1. Multi-byte UTF-8 boundary checks for is_path_prefix and normalize_path.
        let unix_base = format!("/srv/{seg}");
        let unix_sibling_utf8 = format!("/srv/{seg}é");
        let unix_child = format!("/srv/{seg}/sub/../leaf/./bin");
        let unix_escape = format!("/srv/{seg}/../../../../etc/passwd");
        assert!(is_path_prefix(HomePlatform::Unix, &unix_base, &unix_base));
        assert!(!is_path_prefix(
            HomePlatform::Unix,
            &unix_base,
            &unix_sibling_utf8
        ));
        assert!(is_path_prefix(HomePlatform::Unix, &unix_base, &unix_child));
        assert!(!is_path_prefix(
            HomePlatform::Unix,
            &unix_base,
            &unix_escape
        ));
        // Non-char-boundary length alignment probe (2-byte/4-byte UTF-8 lead/continuation byte).
        assert!(!is_path_prefix(HomePlatform::Unix, "/srv/a", "/srv/é"));
        assert!(!is_path_prefix(HomePlatform::Unix, "/srv/α", "/srv/🚀"));
        hasher.write_str(&normalize_path(HomePlatform::Unix, &unix_child));
        hasher.write_str(&normalize_path(HomePlatform::Unix, &unix_escape));

        // 2. UNC, verbatim, volume GUID, drive-relative, and case/slash normalization.
        let win_plain = format!(r"{drive}:\Users\{seg}\Hexu\Bin");
        let win_verbatim = format!(r"\\?\{drive}:\users\{seg}\hexu\bin\");
        let win_fwd = format!("{drive}:/Users/{seg}/Hexu/Bin/");
        assert!(same_windows_path(&win_plain, &win_verbatim));
        assert!(same_windows_path(&win_plain, &win_fwd));
        assert!(same_path(HomePlatform::Windows, &win_plain, &win_verbatim));
        assert_eq!(
            strip_verbatim_prefix(&win_verbatim).as_ref(),
            &win_verbatim[4..]
        );

        let unc_verbatim = format!(r"\\?\UNC\srv{seed}\share\{seg}\bin");
        let unc_regular = format!(r"\\SRV{seed}\SHARE\{seg}\bin\");
        assert!(same_windows_path(&unc_verbatim, &unc_regular));
        let unc_norm = normalize_path(
            HomePlatform::Windows,
            &format!(r"\\srv{seed}\share\a\..\{seg}"),
        );
        assert_eq!(unc_norm, format!(r"\\srv{seed}\share\{seg}"));
        hasher.write_str(&unc_norm);
        hasher.write_str(&normalize_windows_path(&win_verbatim));

        // 3. Windows PATH merge hardening (dedup, semicolon injection, NUL rejection).
        let existing_path = format!(r"C:\Windows\System32;  {drive}:\Tools\{seg}\  ");
        let merged = merge_windows_path(&existing_path, &win_fwd).expect("new dir should append");
        assert!(merged.ends_with(&format!(r"{drive}:\Users\{seg}\Hexu\Bin")));
        // Re-merging with different case/slashes/quotes must return None (idempotent).
        let quoted_dup = format!("\"{win_plain}\\\"");
        assert_eq!(merge_windows_path(&merged, &quoted_dup), None);
        // Semicolon and NUL injections always fail closed.
        let injected_semi = format!(r"{drive}:\Hexu;C:\Evil_{seed}");
        let injected_nul = format!("{drive}:\\Hexu\0evil");
        assert_eq!(merge_windows_path(&existing_path, &injected_semi), None);
        assert_eq!(merge_windows_path(&existing_path, &injected_nul), None);
        assert_eq!(merge_windows_path(&existing_path, "   "), None);
        hasher.write_str(&merged);

        // 4. Junction reparse buffer policy: accept local drive & Volume GUID, reject UNC / traversal / NUL.
        let local_target = format!(r"{drive}:\Users\{seg}\.paseo");
        let vol_guid_target =
            format!(r"\\?\Volume{{12345678-abcd-ef01-2345-{seed:012x}}}\Hexu\{seg}");
        let j_local = build_junction_reparse_buffer(&local_target).expect("valid local target");
        let j_vol = build_junction_reparse_buffer(&vol_guid_target).expect("valid volume target");
        assert!(j_local.len() >= 16 && j_vol.len() >= 16);
        assert!(build_junction_reparse_buffer(&unc_regular).is_err());
        assert!(build_junction_reparse_buffer(&unc_verbatim).is_err());
        assert!(build_junction_reparse_buffer(&format!(r"\??\UNC\srv{seed}\share\paseo")).is_err());
        assert!(build_junction_reparse_buffer(&format!(r"{drive}:\Users\..\Escape")).is_err());
        assert!(build_junction_reparse_buffer(&format!("{drive}:\\Users\0nul")).is_err());
        hasher.write_u64(j_local.len() as u64);
        hasher.write_u64(j_vol.len() as u64);

        // 5. resolve_hexu_layout / resolve_layout / resolve_paseo_default precedence & plugin parity.
        let (user_home, cwd, cli_raw, hexu_raw, paseo_raw) = match platform {
            HomePlatform::Unix => (
                format!("/home/user_{seed}"),
                format!("/work/{seg}"),
                if seed % 3 == 0 {
                    Some(format!("~/cli_{seg}"))
                } else if seed % 3 == 1 {
                    Some("   ".to_owned())
                } else {
                    None
                },
                if seed % 2 == 0 {
                    Some(format!("/opt/hexu_{seg}/../hexu_{seed}"))
                } else {
                    Some(format!("bad\0hexu_{seed}"))
                },
                Some(format!("/var/paseo_{seg}")),
            ),
            HomePlatform::Windows => (
                format!(r"{drive}:\Users\u{seed}"),
                format!(r"{drive}:\Work\{seg}"),
                if seed % 3 == 0 {
                    Some(format!(r"~\cli_{seg}"))
                } else if seed % 3 == 1 {
                    Some(format!("bad\0cli_{seed}"))
                } else {
                    None
                },
                if seed % 2 == 0 {
                    Some(format!(r"{drive}:\Hexu\{seg}\.\root"))
                } else {
                    None
                },
                Some(format!(r"{drive}:\Paseo\{seg}")),
            ),
        };
        let env_inputs = HexuHomeEnv {
            platform,
            user_home: &user_home,
            cwd: &cwd,
            cli_home: cli_raw.as_deref(),
            hexu_home: hexu_raw.as_deref(),
            paseo_home: paseo_raw.as_deref(),
        };
        let layout = resolve_hexu_layout(&env_inputs);
        let plugin_layout = plugin.resolve_layout(&env_inputs);
        assert_eq!(layout, plugin_layout);
        let src = plugin.resolve_source(env_inputs.cli_home, env_inputs.hexu_home);
        assert_eq!(layout.source, src);
        let expected_src = if non_blank(env_inputs.cli_home).is_some() {
            HexuHomeSource::CliOverride
        } else if non_blank(env_inputs.hexu_home).is_some() {
            HexuHomeSource::HexuHomeEnv
        } else {
            HexuHomeSource::DefaultUserHome
        };
        assert_eq!(src, expected_src);
        assert!(is_path_prefix(platform, &layout.hexu_home, &layout.bin_dir));
        assert!(is_path_prefix(
            platform,
            &layout.hexu_home,
            &layout.server_paseo_dir
        ));
        assert!(is_path_prefix(
            platform,
            &layout.hexu_home,
            &layout.legacy_paseo_dir
        ));
        let resolved_legacy = resolve_layout(&env_inputs);
        assert!(!resolved_legacy.server_paseo.is_empty());
        let default_paseo = resolve_paseo_default(
            platform,
            &user_home,
            &cwd,
            env_inputs.cli_home,
            env_inputs.paseo_home,
        );
        assert!(!default_paseo.is_empty());
        hasher.write_str(&layout.hexu_home);
        hasher.write_str(&layout.upstream_paseo_dir);
        hasher.write_str(&expand_and_resolve(
            platform,
            "~/nested/../ok",
            &user_home,
            &cwd,
        ));

        // 6. Secret-canary home env sanitization & diagnostics (zero leakage in Display & Debug).
        let secret_hexu_clean = format!("/srv/{}/hexu", canaries.path_secret);
        let secret_hexu_nul = format!("/srv/{}\0bad", canaries.path_secret);
        let secret_hexu_c1 = format!("/srv/{}\u{0085}ctrl", canaries.path_secret);
        let secret_paseo = format!("/srv/{}/paseo", canaries.password);
        let secret_home = format!("/home/{}", canaries.token);

        let home_probe = HomeProbe {
            has_override: rng.next_bool(),
            server_paseo_present: rng.next_bool(),
            legacy_paseo_present: rng.next_bool(),
            upstream_present: rng.next_bool(),
        };
        let conflict_probe = ConflictProbe {
            conflicting_writer_lock: rng.next_bool(),
            broken_link: rng.next_bool(),
            split_homes: rng.next_bool(),
            identity_mismatch: rng.next_bool(),
            needs_alias_link: rng.next_bool(),
        };

        let sel = plugin.resolve(home_probe);
        let pre = plugin.preflight(conflict_probe);
        assert_eq!(sel, plugin.resolve_paseo_home(home_probe));
        assert_eq!(pre, plugin.preflight_paseo_home(conflict_probe));

        // Clean path case.
        let sanitized = resolve_home_env(
            Some(&secret_hexu_clean),
            Some(&secret_paseo),
            Some(&secret_home),
        )
        .expect("clean home env should resolve");
        assert_eq!(sanitized.source(), HomeEnvSource::HexuHome);
        assert_surface_secret_free("SanitizedHomeEnv", &sanitized, &canaries, seed, &mut hasher);
        assert!(sanitized.to_string().contains(REDACTED_HOME_VALUE));
        let env_diag = sanitized.diagnostic();
        assert_surface_secret_free(
            "HomeEnvDiagnostic(ok)",
            &env_diag,
            &canaries,
            seed,
            &mut hasher,
        );

        let res_diag = HomeResolutionDiagnostic::evaluate_env(
            platform,
            Some(&secret_hexu_clean),
            Some(&secret_paseo),
            Some(&secret_home),
            home_probe,
            conflict_probe,
        );
        assert_eq!(
            res_diag.allows_write(),
            matches!(pre, PreflightStatus::Ready | PreflightStatus::NeedsLink)
        );
        assert_surface_secret_free(
            "HomeResolutionDiagnostic(ok)",
            &res_diag,
            &canaries,
            seed,
            &mut hasher,
        );

        // NUL and Unicode C1 control-char fail-closed cases must never leak canaries.
        let nul_err = resolve_home_env(
            Some(&secret_hexu_nul),
            Some(&secret_paseo),
            Some(&secret_home),
        )
        .unwrap_err();
        assert_eq!(nul_err.kind(), HomeEnvErrorKind::ContainsNul);
        assert_surface_secret_free("HomeEnvError(nul)", &nul_err, &canaries, seed, &mut hasher);

        let c1_err = resolve_home_env(
            Some(&secret_hexu_c1),
            Some(&secret_paseo),
            Some(&secret_home),
        )
        .unwrap_err();
        assert_eq!(c1_err.kind(), HomeEnvErrorKind::ContainsControlChar);
        assert_surface_secret_free("HomeEnvError(c1)", &c1_err, &canaries, seed, &mut hasher);

        let err_diag = HomeEnvDiagnostic::evaluate(
            Some(&secret_hexu_c1),
            Some(&secret_paseo),
            Some(&secret_home),
        );
        assert!(!err_diag.is_ok());
        assert_surface_secret_free(
            "HomeEnvDiagnostic(err)",
            &err_diag,
            &canaries,
            seed,
            &mut hasher,
        );

        let blocked_diag = HomeResolutionDiagnostic::evaluate_env(
            platform,
            Some(&secret_hexu_nul),
            Some(&secret_paseo),
            Some(&secret_home),
            home_probe,
            conflict_probe,
        );
        assert!(blocked_diag.is_blocking());
        assert!(!blocked_diag.allows_write());
        assert_surface_secret_free(
            "HomeResolutionDiagnostic(blocked)",
            &blocked_diag,
            &canaries,
            seed,
            &mut hasher,
        );

        assert_eq!(
            sanitize_env_value(&format!("  {secret_hexu_clean}  ")),
            Ok(secret_hexu_clean.as_str())
        );
    }

    hasher.finish()
}

fn run_network_backoff_pacer_soak_pass() -> u64 {
    let mut hasher = Fnv1a64::new();

    for seed in 0..SOAK_SEEDS {
        let mut rng = SplitMix64::new(0x4E45_5457_4F52_4B00 ^ seed.wrapping_mul(0x9e37_79b9));

        // 1. BackoffPolicy & RetryState saturation, shift overflow, and floor/cap invariants.
        let initial_ms = match rng.next_usize(6) {
            0 => 0,
            1 => 1,
            2 => 50,
            3 => 250,
            4 => 60_000,
            _ => u64::MAX / 2,
        };
        let max_ms = match rng.next_usize(6) {
            0 => 0,
            1 => 1,
            2 => 100,
            3 => 10_000,
            4 => 300_000,
            _ => u64::MAX / 2,
        };
        let max_attempts = match rng.next_usize(5) {
            0 => Some(0),
            1 => Some(1),
            2 => Some(4),
            3 => Some(8),
            _ => None,
        };
        let jitter_bps = match rng.next_usize(5) {
            0 => 0,
            1 => 500,
            2 => 2_500,
            3 => 5_000,
            _ => u16::MAX,
        };
        let policy = BackoffPolicy {
            initial_delay: Duration::from_millis(initial_ms),
            max_delay: Duration::from_millis(max_ms),
            max_attempts,
            jitter_ratio_bps: jitter_bps,
        };
        // Test saturated high attempt numbers including u32::MAX.
        for attempt in [0u32, 1, 5, 31, 62, 63, 1_000, u32::MAX] {
            let sample = rng.next_u64();
            let d = policy.delay_for_attempt(attempt, sample);
            assert!(
                d >= MIN_BACKOFF_DELAY,
                "seed={seed} attempt={attempt} d={d:?}"
            );
            assert!(
                d.as_nanos() <= net_policy::effective_cap_ns(policy.max_delay.as_nanos()),
                "seed={seed} attempt={attempt} d={d:?}"
            );
            hasher.write_u64(d.as_nanos() as u64);
        }
        assert_eq!(net_policy::saturating_next_attempt(u32::MAX), u32::MAX);
        assert_eq!(
            net_policy::clamp_jitter_bps(jitter_bps),
            jitter_bps.min(net_policy::MAX_JITTER_BPS)
        );

        let mut retry_state = RetryState::new(policy, seed_from_str(&format!("seed-{seed}")));
        let mut yielded = 0u32;
        for _ in 0..12 {
            match retry_state.next_delay() {
                Some(d) => {
                    assert!(d >= MIN_BACKOFF_DELAY);
                    yielded += 1;
                    hasher.write_u64(d.as_millis() as u64);
                }
                None => {
                    assert!(retry_state.is_exhausted());
                    break;
                }
            }
        }
        if let Some(limit) = max_attempts {
            assert_eq!(yielded, limit.saturating_sub(1));
        }

        // 2. ConnectBurstPacer adversarial clock skew (backward jumps, u64::MAX saturation, fairness).
        let max_burst = ((rng.next_u64() % 6) + 1) as u32;
        let refill_per_10s = match rng.next_usize(4) {
            0 => 10,
            1 => 20,
            2 => 50,
            _ => 100,
        };
        let pacer_cfg =
            BurstPacerConfig::new(max_burst, refill_per_10s).with_jitter_bps(jitter_bps);
        assert!(pacer_cfg.jitter_bps <= pacer_policy::MAX_PACER_JITTER_BPS);
        let mut pacer = ConnectBurstPacer::with_jitter_seed(pacer_cfg, rng.next_u64());
        let mut clock_ms = 10_000u64 + (rng.next_u64() % 50_000);
        let mut prev_skew_events = 0u64;

        for step in 0..24u64 {
            let target_id = (rng.next_u64() % 5) + 1;
            let sample_clock = match step % 6 {
                // Backward clock skew!
                2 => clock_ms.saturating_sub(1 + (rng.next_u64() % 20_000)),
                // u64::MAX saturation on late steps!
                5 if step >= 18 => u64::MAX,
                // Forward progress.
                _ => {
                    clock_ms = clock_ms.saturating_add(rng.next_u64() % 1_500);
                    clock_ms
                }
            };
            let before_tokens = pacer.snapshot(sample_clock).available_tokens;
            let decision = pacer.try_acquire_for(sample_clock, target_id);
            let snap = pacer.snapshot(sample_clock);
            assert!(snap.available_tokens <= max_burst);
            assert!(snap.clock_skew_events >= prev_skew_events);
            if sample_clock < snap.last_refill_ms {
                // Backward clock jump must never mint tokens above previous snapshot.
                assert!(snap.available_tokens <= before_tokens);
            }
            prev_skew_events = snap.clock_skew_events;
            match decision {
                PaceDecision::Allow => hasher.write_u8(1),
                PaceDecision::DelayMs(ms) => {
                    assert!(ms > 0);
                    hasher.write_u8(2);
                    hasher.write_u64(ms);
                }
            }
        }

        // 3. RFC 9110 Retry-After, HTTP status parity, byte limit, retry schedule, redirect defense.
        let now_epoch = 1_709_208_000u64.saturating_add(rng.next_u64() % 86_400);
        let delta_hdr = match rng.next_usize(5) {
            0 => "0".to_owned(),
            1 => format!("  {}  ", rng.next_u64() % 600),
            2 => "99999999999999999999999999".to_owned(),
            3 => "Thu, 29 Feb 2024 12:00:30 GMT".to_owned(),
            _ => "Mon, 29 Feb 2100 00:00:00 GMT".to_owned(),
        };
        let parsed_ra = parse_retry_after_at(&delta_hdr, now_epoch);
        let clamped_ra = clamp_retry_delay(
            Duration::from_millis(250),
            parsed_ra,
            Duration::from_secs(30),
        );
        assert!(clamped_ra >= MIN_BACKOFF_DELAY && clamped_ra <= Duration::from_secs(30));
        hasher.write_u64(clamped_ra.as_millis() as u64);

        let status = (rng.next_u64() % 650) as u16;
        let expected_retry = status <= 599
            && net_policy::is_retryable_error_kind(net_policy::ERROR_KIND_HTTP, status);
        assert_eq!(
            classify_http_status(status) == RetryClass::Retryable,
            expected_retry
        );
        let limit = 1024 + (rng.next_u64() % 4096);
        assert!(check_response_byte_limit(limit, limit));
        assert!(!check_response_byte_limit(limit + 1, limit));

        let sched_policy = BackoffPolicy {
            initial_delay: Duration::from_millis(25),
            max_delay: Duration::from_secs(2),
            max_attempts: Some(4),
            jitter_ratio_bps: 2_000,
        };
        let mut sleeps = Vec::new();
        let outcome: Result<u32, &'static str> = run_retry_schedule_with(
            sched_policy,
            seed,
            |attempt| {
                if seed % 5 == 0 && attempt == 1 {
                    AttemptOutcome::FailFast("fatal")
                } else if attempt == (seed % 4) as u32 {
                    AttemptOutcome::Ok(attempt)
                } else {
                    AttemptOutcome::Retryable {
                        error: "transient",
                        retry_after: parsed_ra,
                    }
                }
            },
            |d| {
                assert!(d >= MIN_BACKOFF_DELAY && d <= sched_policy.max_delay);
                sleeps.push(d.as_millis() as u64);
            },
        );
        hasher.write_bool(outcome.is_ok());
        for s in sleeps {
            hasher.write_u64(s);
        }

        // Redirect allowlist & downgrade/credential/CRLF hardening.
        let origin = "https://github.com/hexuai/hexu-cli/releases/download/hexu-v1.0.0/hexu";
        let allowed_cdn = format!("https://objects.githubusercontent.com/assets/s{seed}/hexu.bin");
        assert!(resolve_and_validate_redirect(origin, &allowed_cdn).is_ok());
        assert_eq!(
            validate_redirect_target(origin, "http://objects.githubusercontent.com/downgrade"),
            Err(RedirectRejectReason::SchemeDowngrade)
        );
        assert_eq!(
            validate_redirect_target(
                origin,
                &format!("https://u:p{seed}@objects.githubusercontent.com/cred")
            ),
            Err(RedirectRejectReason::EmbeddedCredentials)
        );
        assert_eq!(
            validate_redirect_target(
                origin,
                &format!("https://github.com.evil{seed}.test/hijack")
            ),
            Err(RedirectRejectReason::DisallowedHost)
        );
    }

    hasher.finish()
}

fn run_updates_selection_soak_pass() -> u64 {
    let mut hasher = Fnv1a64::new();
    let plugin = UpdatesSelectionPlugin;

    let components = [
        ReleaseComponent::Cli,
        ReleaseComponent::Ui,
        ReleaseComponent::Server,
        ReleaseComponent::Packages,
        ReleaseComponent::Installer,
        ReleaseComponent::Any,
    ];
    let channels = [ReleaseChannel::Stable, ReleaseChannel::Prerelease];

    for seed in 0..SOAK_SEEDS {
        let mut rng = SplitMix64::new(0x5345_4C45_4354_0000 ^ seed.wrapping_mul(0x9e37_79b9));
        let canaries = SecretCanaries::from_rng(&mut rng, seed);

        // 1. Scalar component_policy & diagnostic_policy cross-checks.
        let req_track = (rng.next_u64() % 10) as u8;
        let tag_track = (rng.next_u64() % 10) as u8;
        let track_ok = sel_comp_policy::component_matches_track(req_track, tag_track);
        if req_track >= 6 {
            assert!(!track_ok);
        }
        let first_byte = (rng.next_u64() % 128) as u8;
        let suffix_len = rng.next_usize(25);
        let suffix_ok = sel_comp_policy::is_valid_build_suffix_digit_start(first_byte, suffix_len);
        assert_eq!(
            suffix_ok,
            (b'1'..=b'9').contains(&first_byte) && (1..=20).contains(&suffix_len)
        );
        hasher.write_bool(track_ok);
        hasher.write_bool(suffix_ok);

        // 2. Build an adversarial mixed release feed with secret canaries embedded in unsafe/valid tags.
        let major = (rng.next_u64() % 5) + 1;
        let minor = rng.next_u64() % 12;
        let patch = rng.next_u64() % 20;
        let build = (rng.next_u64() % 9) + 1;
        let tag_strings = vec![
            format!("hexu-v{major}.{minor}.{patch}"),
            format!("hexu-v{major}.{minor}.{patch}-{build}"),
            format!("hexu-v{major}.{minor}.{patch}-0{build}"), // leading zero malformed
            format!("hexu-v{major}.{minor}.999999999999999999999"), // u64 overflow
            format!("hexu-packages-v{major}.{minor}.{}", patch + 1),
            format!("hexu-ui-v{major}.{minor}.{patch}"),
            format!("hexu-server-v{major}.{minor}.{patch}"),
            format!("hexu-installer-v{major}.{minor}.{patch}"),
            format!("v{}.{}.{}", major + 3, minor, patch), // legacy higher number
            format!("v{major}.{minor}.{patch}-rc.{build}"),
            format!("hexu-ui-no-digits-{}", canaries.tag_secret),
            format!("../escape/{}", canaries.tag_secret),
            format!("https://u:{}@evil.test/v1.0.0", canaries.password),
            format!("hexu-v1.0.0\u{202E}{}", canaries.token),
            format!("hexu-v{}.0.0", u64::MAX),
            ".".to_owned(),
        ];

        let mut candidates: Vec<ReleaseCandidate<'_>> = tag_strings
            .iter()
            .enumerate()
            .map(|(idx, tag)| ReleaseCandidate {
                tag: tag.as_str(),
                draft: idx == 0 && rng.next_bool(),
                prerelease: (idx == 1 || idx == 9) && rng.next_bool(),
                has_required_asset: !(idx == 4 && rng.next_bool()),
            })
            .collect();

        let channel = *rng.choose(&channels);
        let component = *rng.choose(&components);

        // Verify zero canary leakage on every candidate's Debug + inspection surfaces.
        for cand in &candidates {
            assert_no_canary_in_text(
                "ReleaseCandidate::Debug",
                &format!("{cand:?}"),
                &canaries,
                seed,
            );
            match inspect_candidate_for_component(*cand, channel, component) {
                Ok(info) => {
                    assert_surface_secret_free(
                        "TagInspection",
                        &info,
                        &canaries,
                        seed,
                        &mut hasher,
                    );
                }
                Err(reason) => {
                    assert_surface_secret_free(
                        "TagRejectionReason",
                        &reason,
                        &canaries,
                        seed,
                        &mut hasher,
                    );
                }
            }
            let _ = inspect_tag_for_component(cand.tag, component);
            let _ = is_safe_tag(cand.tag);
        }

        // Compare plugin vs API vs summary selection.
        let plugin_pick = plugin.select_release_for_component(&candidates, channel, component);
        let api_pick = select_component_release(&candidates, channel, component);
        let (summary_pick, summary) =
            select_component_release_with_summary(&candidates, channel, component);
        assert_eq!(plugin_pick, api_pick, "seed={seed} component={component:?}");
        assert_eq!(
            api_pick, summary_pick,
            "seed={seed} component={component:?}"
        );
        assert_eq!(summary.selected_tag(&candidates), summary_pick);
        assert!(summary.counts_consistent());
        assert!(sel_diag::summary_counts_consistent(
            summary.total_candidates,
            summary.eligible_candidates,
            summary.rejected_total(),
        ));
        assert_eq!(summary.total_candidates, candidates.len());
        assert_surface_secret_free(
            "ReleaseSelectionSummary",
            &summary,
            &canaries,
            seed,
            &mut hasher,
        );

        // Permutation invariance: shuffling the feed must select the exact same release and counts.
        let mut shuffled = candidates.clone();
        rng.shuffle(&mut shuffled);
        let (shuffled_pick, shuffled_summary) =
            select_component_release_with_summary(&shuffled, channel, component);
        assert_eq!(
            shuffled_pick, summary_pick,
            "seed={seed} permutation changed pick"
        );
        assert_eq!(
            shuffled_summary.eligible_candidates,
            summary.eligible_candidates
        );
        assert_eq!(shuffled_summary.rejected_total(), summary.rejected_total());
        assert_eq!(
            shuffled_summary.rejected_unsafe_tag,
            summary.rejected_unsafe_tag
        );
        assert_eq!(
            shuffled_summary.rejected_malformed_tag,
            summary.rejected_malformed_tag
        );
        assert_eq!(
            shuffled_summary.rejected_numeric_overflow,
            summary.rejected_numeric_overflow
        );

        // Pairwise tag ranking antisymmetry on valid tags.
        let tag_a = &tag_strings[0];
        let tag_b = &tag_strings[1];
        if let (Some(ab), Some(ba)) = (
            compare_release_tags(tag_a, tag_b),
            compare_release_tags(tag_b, tag_a),
        ) {
            assert_eq!(ab, ba.reverse());
        }
        let _ = compare_release_rank(tag_a, tag_b);

        // Package feed & asset fallback routing parity.
        let expected_feed = if seed % 2 == 0 {
            PackageFeed::PackagesRepo
        } else {
            PackageFeed::LegacyUiRepo
        };
        let feed = plugin.package_feed(if seed % 2 == 0 {
            "hexu-ui-macos.dmg"
        } else {
            "hexu-ui-windows-x64.exe"
        });
        assert_eq!(feed, expected_feed);
        for outcome in [
            AssetLookupOutcome::Found,
            AssetLookupOutcome::NotFound,
            AssetLookupOutcome::TransientError,
            AssetLookupOutcome::IntegrityError,
        ] {
            let plugin_act = plugin.next_asset_source(feed, outcome);
            let api_act = resolve_next_asset_action(feed, outcome);
            assert_eq!(plugin_act, api_act);
            if outcome == AssetLookupOutcome::IntegrityError {
                assert_eq!(plugin_act, NextAssetAction::SurfaceError);
            }
            assert_surface_secret_free("PackageFeed", &feed, &canaries, seed, &mut hasher);
            assert_surface_secret_free(
                "AssetLookupOutcome",
                &outcome,
                &canaries,
                seed,
                &mut hasher,
            );
            assert_surface_secret_free(
                "NextAssetAction",
                &plugin_act,
                &canaries,
                seed,
                &mut hasher,
            );
        }

        // Installer net helper parity on randomized JSON feeds.
        let json_cli = vec![
            rel_json(&tag_strings[0], false, false, &["hexu-linux-x64"]),
            rel_json(&tag_strings[1], false, false, &["hexu-linux-x64"]),
            rel_json(&tag_strings[2], false, false, &["hexu-linux-x64"]),
            rel_json(&tag_strings[11], false, false, &["hexu-linux-x64"]),
        ];
        let picked_cli = select_from_list(&json_cli, "hexu-linux-x64", "cli");
        assert_eq!(picked_cli, Some(tag_strings[1].as_str()));

        let pkg_json = vec![rel_json(
            &tag_strings[4],
            false,
            false,
            &["hexu-ui-macos.dmg"],
        )];
        let ui_json = vec![rel_json(
            &tag_strings[5],
            false,
            false,
            &["hexu-ui-macos.dmg"],
        )];
        let chosen_ui = select_ui_from_lists(&pkg_json, &ui_json, "hexu-ui-macos.dmg").unwrap();
        assert_eq!(chosen_ui.repo, PACKAGES_REPO);
        hasher.write_str(&chosen_ui.tag);

        let daemon_json = vec![
            rel_json(&tag_strings[8], false, false, &["hexu-server-linux-x64"]),
            rel_json(&tag_strings[6], false, false, &["hexu-server-linux-x64"]),
        ];
        let chosen_daemon = select_daemon_from_list(
            &daemon_json,
            &[
                "hexu-server-linux-x64".to_owned(),
                "hexud-linux-x64".to_owned(),
            ],
        )
        .unwrap();
        assert_eq!(chosen_daemon.tag, tag_strings[6]);

        let fb = resolve_ui_latest_fallback("hexu-ui-macos.dmg", &tag_strings[5], |repo, _, _| {
            if repo == PACKAGES_REPO {
                Ok(None)
            } else {
                Ok(Some("a".repeat(64)))
            }
        })
        .unwrap()
        .unwrap();
        assert_eq!(fb.repo, UI_REPO);
        candidates.clear();
    }

    hasher.finish()
}

fn run_updates_replacement_soak_pass() -> u64 {
    let mut hasher = Fnv1a64::new();
    let plugin = UpdatesReplacementPlugin;
    let all_events = [
        ReplacementEvent::TargetAbsent,
        ReplacementEvent::SlotAllocated,
        ReplacementEvent::HardLinkOk,
        ReplacementEvent::HardLinkErr,
        ReplacementEvent::MoveOriginalOk,
        ReplacementEvent::MoveOriginalErr,
        ReplacementEvent::InstallOk,
        ReplacementEvent::InstallErr,
        ReplacementEvent::RestoreOk,
        ReplacementEvent::RestoreErr,
    ];
    let reserved_dos = [
        "CON.exe", "PRN.exe", "AUX.exe", "NUL.exe", "COM1.exe", "LPT9.exe",
    ];

    for seed in 0..SOAK_SEEDS {
        let mut rng = SplitMix64::new(0x5245_504C_4143_4500 ^ seed.wrapping_mul(0x9e37_79b9));
        let canaries = SecretCanaries::from_rng(&mut rng, seed);
        let platform = if rng.next_bool() {
            ReplacementPlatform::WindowsExe
        } else {
            ReplacementPlatform::Posix
        };

        // 1. Adversarial staging pair validation with embedded secret canaries.
        let (good_target, good_staged, bad_cases): (
            String,
            String,
            Vec<(String, String, StagingPathError)>,
        ) = match platform {
            ReplacementPlatform::Posix => (
                format!("/opt/{}/bin/hexu", canaries.path_secret),
                format!("/opt/{}/bin/.hexu.stage.{seed}", canaries.path_secret),
                vec![
                    (
                        format!("/opt/{}/bin/hexu", canaries.path_secret),
                        format!("/tmp/{}/.hexu.stage", canaries.password),
                        StagingPathError::DifferentParentDirectory,
                    ),
                    (
                        format!("/opt/{}/../escape/hexu", canaries.path_secret),
                        format!("/opt/{}/bin/.hexu.stage", canaries.path_secret),
                        StagingPathError::PathTraversal,
                    ),
                    (
                        format!("/opt/{}/bin/hexu", canaries.path_secret),
                        format!("/opt/{}/bin/.hexu.1.old", canaries.path_secret),
                        StagingPathError::BackupSlotCollision,
                    ),
                    (
                        format!("/opt/{}/bin/hexu\0nul", canaries.token),
                        format!("/opt/{}/bin/.hexu.stage", canaries.path_secret),
                        StagingPathError::ControlCharacter,
                    ),
                ],
            ),
            ReplacementPlatform::WindowsExe => {
                let dos = *rng.choose(&reserved_dos);
                (
                    format!(r"C:\Hexu\{}\hexu.exe", canaries.path_secret),
                    format!(r"C:\Hexu\{}\.hexu.stage.{seed}", canaries.path_secret),
                    vec![
                        (
                            format!(r"C:\Hexu\{}\{dos}", canaries.path_secret),
                            format!(r"C:\Hexu\{}\.hexu.stage", canaries.path_secret),
                            StagingPathError::ReservedDeviceName,
                        ),
                        (
                            format!(r"\\server\{}\hexu.exe", canaries.password),
                            format!(r"\\server\{}\.hexu.stage", canaries.password),
                            StagingPathError::UnsupportedPrefix,
                        ),
                        (
                            format!(r"C:\Hexu\{}\hexu.txt", canaries.path_secret),
                            format!(r"C:\Hexu\{}\.hexu.stage", canaries.path_secret),
                            StagingPathError::InvalidWindowsExecutable,
                        ),
                        (
                            format!(r"C:\Hexu\{}\hexu.exe", canaries.path_secret),
                            format!(r"C:\Hexu\{}\HEXU.EXE.OLD", canaries.path_secret),
                            StagingPathError::BackupSlotCollision,
                        ),
                    ],
                )
            }
        };

        assert_eq!(
            validate_staging_pair(&good_target, &good_staged, platform),
            Ok(())
        );
        for (t, s, expected_err) in bad_cases {
            let err = validate_staging_pair(&t, &s, platform).unwrap_err();
            assert_eq!(err, expected_err, "seed={seed}");
            assert_surface_secret_free("StagingPathError", &err, &canaries, seed, &mut hasher);

            let diag = ReplacementDiagnostic {
                platform,
                state: ReplacementState::Start,
                effect: plugin.effect(ReplacementState::Start),
                allocated_slot: Some(BackupSlot::Numbered((seed as u32 % 10) + 1)),
                retry_decision: Some(plugin.retry_decision(WIN_ERROR_SHARING_VIOLATION, seed * 10)),
                staging_error: Some(err),
                posix_fallback: Some(plan_posix_rename_fallback(
                    PosixRenameError::TextFileBusy,
                    true,
                    true,
                    seed * 10,
                )),
            };
            assert_surface_secret_free(
                "ReplacementDiagnostic",
                &diag,
                &canaries,
                seed,
                &mut hasher,
            );
        }

        // 2. Backup slot parsing, 1-based bounds, allocation & recovery permutation invariance.
        let target_name = if platform == ReplacementPlatform::WindowsExe {
            "hexu.exe"
        } else {
            "hexu"
        };
        let slot_idx = ((rng.next_u64() % 10) + 1) as u32;
        assert_eq!(
            parse_backup_slot_name(
                target_name,
                &format!(".{target_name}.{slot_idx}.old"),
                platform
            ),
            Some(BackupSlot::Numbered(slot_idx))
        );
        assert_eq!(
            parse_backup_slot_name(
                target_name,
                &format!(".{target_name}.0{slot_idx}.old"),
                platform
            ),
            None
        );
        assert_eq!(
            parse_backup_slot_name(target_name, &format!("{target_name}.old"), platform),
            Some(BackupSlot::Legacy)
        );
        assert!(is_valid_numbered_backup_slot(
            BackupSlot::Numbered(slot_idx),
            10
        ));
        assert!(!is_valid_numbered_backup_slot(BackupSlot::Numbered(0), 10));
        assert!(!is_valid_numbered_backup_slot(BackupSlot::Numbered(11), 10));
        assert!(!is_valid_numbered_backup_slot(BackupSlot::Legacy, 10));
        assert!(staging_policy::is_valid_backup_slot_index(slot_idx, 10));

        let mut probes = vec![
            SlotProbe {
                slot: BackupSlot::Legacy,
                reclaimable: true,
            },
            SlotProbe {
                slot: BackupSlot::Numbered(3),
                reclaimable: rng.next_bool(),
            },
            SlotProbe {
                slot: BackupSlot::Numbered(1),
                reclaimable: rng.next_bool(),
            },
            SlotProbe {
                slot: BackupSlot::Numbered(7),
                reclaimable: rng.next_bool(),
            },
            SlotProbe {
                slot: BackupSlot::Numbered(2),
                reclaimable: rng.next_bool(),
            },
        ];
        let slot_pick = plugin.select_backup_slot(&probes);
        assert_ne!(slot_pick, Some(BackupSlot::Legacy));
        rng.shuffle(&mut probes);
        assert_eq!(plugin.select_backup_slot(&probes), slot_pick);

        let mut recovery_cands = vec![
            BackupCandidate {
                slot: BackupSlot::Legacy,
                readable: rng.next_bool(),
                modified_at: u128::from(rng.next_u64() % 5),
            },
            BackupCandidate {
                slot: BackupSlot::Numbered(0),
                readable: rng.next_bool(),
                modified_at: u128::from(rng.next_u64() % 5),
            },
            BackupCandidate {
                slot: BackupSlot::Numbered(2),
                readable: rng.next_bool(),
                modified_at: u128::from(rng.next_u64() % 5),
            },
            BackupCandidate {
                slot: BackupSlot::Numbered(1),
                readable: rng.next_bool(),
                modified_at: u128::from(rng.next_u64() % 5),
            },
        ];
        let rec_pick = plugin.select_recovery_backup(&recovery_cands);
        rng.shuffle(&mut recovery_cands);
        assert_eq!(plugin.select_recovery_backup(&recovery_cands), rec_pick);

        // 3. Replacement FSM randomized transitions, POSIX fallback & rollback zero-data-loss.
        let mut state = ReplacementState::Start;
        for _ in 0..8 {
            let ev = *rng.choose(&all_events);
            let next = plugin.transition(state, ev);
            if state.is_terminal() {
                assert_eq!(next, state, "terminal state must be absorbing");
            }
            let rb_true = safe_rollback_state(state, true);
            let rb_false = safe_rollback_state(state, false);
            assert_ne!(rb_true, ReplacementState::Completed);
            assert_ne!(rb_false, ReplacementState::Completed);
            state = next;
            hasher.write_u8(state.as_code());
        }

        let errno = *rng.choose(&[4, 11, 18, 26, 35, 13, 2, -1]);
        let same_dir = rng.next_bool();
        let has_slot = rng.next_bool();
        let elapsed = if rng.next_bool() {
            rng.next_u64() % RETRY_DEADLINE_MS
        } else {
            RETRY_DEADLINE_MS + (rng.next_u64() % 5_000)
        };
        let p_err = classify_posix_errno(errno);
        let fallback = plan_posix_rename_fallback(p_err, same_dir, has_slot, elapsed);
        if elapsed >= RETRY_DEADLINE_MS && p_err == PosixRenameError::Interrupted {
            assert_eq!(fallback, RenameFallbackAction::SurfaceError);
        }
        hasher.write_str(fallback.as_str());

        let t_ex = rng.next_bool();
        let b_ex = rng.next_bool();
        let s_ex = rng.next_bool();
        let done = rng.next_bool();
        let disp = classify_rollback_disposition(t_ex, b_ex, s_ex, done);
        assert_eq!(
            disp as u8,
            staging_policy::rollback_disposition_code(t_ex, b_ex, s_ex, done)
        );
        if !t_ex {
            assert_ne!(disp, RollbackDisposition::CleanupBackup);
            assert_ne!(disp, RollbackDisposition::CleanupStaged);
            assert_ne!(disp, RollbackDisposition::CompletedNoop);
        }
        hasher.write_u8(disp as u8);

        // Windows retry decision boundary.
        let win_err = *rng.choose(&[
            WIN_ERROR_ACCESS_DENIED,
            WIN_ERROR_SHARING_VIOLATION,
            WIN_ERROR_LOCK_VIOLATION,
            2,
        ]);
        let retry_dec = plugin.retry_decision(win_err, elapsed);
        if elapsed >= RETRY_DEADLINE_MS || win_err == 2 {
            assert_eq!(retry_dec, RetryDecision::SurfaceError);
        } else {
            assert_eq!(
                retry_dec,
                RetryDecision::Retry {
                    delay_ms: RETRY_INTERVAL_MS
                }
            );
        }

        // 4. FencedHandoverState adversarial CAS conflict, bare-read fence, rival candidate & post-commit safety.
        let old_epoch = (rng.next_u64() % 1_000) + 1;
        let standby_epoch = old_epoch + 1 + (rng.next_u64() % 10);
        let cand_id = (rng.next_u64() % 10_000) + 1;
        let pred_cas = (rng.next_u64() % 500) + 1;

        let mut fsm = FencedHandoverState::new(old_epoch, standby_epoch, cand_id, pred_cas);
        assert_eq!(fsm.prepare_standby(), HandoverPhase::StandbyPrepared);
        assert!(!fsm.can_standby_run_side_effects());
        assert_eq!(fsm.begin_quiesce(), HandoverPhase::QuiescingOld);
        assert!(!fsm.can_standby_run_side_effects());

        match seed % 4 {
            0 => {
                // Clean matched commit -> pending rebuild -> StandbyActive -> rollback forbidden.
                let receipt = DurableCommitReceipt {
                    epoch: standby_epoch,
                    candidate_id: cand_id,
                    cas_version: pred_cas + 1,
                };
                assert_eq!(
                    fsm.commit_owner_swap(true, false, DurableCommitOutcome::Confirmed(receipt)),
                    HandoverPhase::OwnerSwapCommitted
                );
                assert!(!fsm.can_standby_run_side_effects());
                assert!(fsm.mark_pending_rebuilt_after_flush());
                assert_eq!(fsm.activate_standby(), HandoverPhase::StandbyActive);
                assert!(fsm.can_standby_run_side_effects());
                // Post-commit rollback must fail closed.
                assert_eq!(fsm.report_rollback(true, true), HandoverPhase::FailedClosed);
            }
            1 => {
                // Ambiguous CAS -> raw tuples (bare & bumped CAS) and tagged Claiming stay
                // PendingFenceRequired -> positive tagged Aborted fence -> verified rollback.
                assert_eq!(
                    fsm.commit_owner_swap(true, false, DurableCommitOutcome::Ambiguous),
                    HandoverPhase::QuiescingOld
                );
                assert!(fsm.commit_outcome_ambiguous());
                assert!(!fsm.can_reactivate_old_owner());
                assert!(!fsm.can_standby_run_side_effects());

                let old_owner_id = if cand_id == 999 { 998 } else { 999 };
                let bare_old = DurableOwnerRecord {
                    epoch: old_epoch,
                    owner_candidate_id: old_owner_id,
                    cas_version: pred_cas,
                };
                assert_eq!(
                    fsm.resolve_durable_owner_record(bare_old),
                    DurableOwnerResolution::PendingFenceRequired
                );
                assert!(fsm.commit_outcome_ambiguous());
                assert!(!fsm.can_reactivate_old_owner());

                let raw_bumped_old = DurableOwnerRecord {
                    epoch: old_epoch,
                    owner_candidate_id: old_owner_id,
                    cas_version: pred_cas + 1,
                };
                assert_eq!(
                    fsm.resolve_durable_owner_record(raw_bumped_old),
                    DurableOwnerResolution::PendingFenceRequired
                );
                assert!(fsm.commit_outcome_ambiguous());
                assert!(!fsm.can_reactivate_old_owner());

                let claiming_old = TaggedOwnerEvidence {
                    status: DurableRecordStatus::Claiming,
                    owner_epoch: old_epoch,
                    owner_candidate_id: old_owner_id,
                    cas_version: pred_cas + 1,
                    attempt_epoch: standby_epoch,
                    attempt_candidate_id: cand_id,
                    attempt_predecessor_cas_version: pred_cas,
                };
                assert_eq!(
                    fsm.resolve_tagged_owner_evidence(claiming_old),
                    DurableOwnerResolution::PendingFenceRequired
                );
                assert!(fsm.commit_outcome_ambiguous());
                assert!(!fsm.can_reactivate_old_owner());

                let aborted_old = TaggedOwnerEvidence {
                    status: DurableRecordStatus::Aborted,
                    owner_epoch: old_epoch,
                    owner_candidate_id: old_owner_id,
                    cas_version: pred_cas + 1,
                    attempt_epoch: standby_epoch,
                    attempt_candidate_id: cand_id,
                    attempt_predecessor_cas_version: pred_cas,
                };
                // Mismatched Aborted attempt fails closed on a parallel clone.
                let mut bad_abort_fsm = fsm;
                assert_eq!(
                    bad_abort_fsm.resolve_tagged_owner_evidence(TaggedOwnerEvidence {
                        attempt_candidate_id: cand_id + 1,
                        ..aborted_old
                    }),
                    DurableOwnerResolution::FailClosed
                );
                assert_eq!(bad_abort_fsm.phase(), HandoverPhase::FailedClosed);
                assert!(!bad_abort_fsm.can_reactivate_old_owner());

                assert_eq!(
                    fsm.resolve_tagged_owner_evidence(aborted_old),
                    DurableOwnerResolution::OldStillOwnsFenced
                );
                assert!(fsm.can_reactivate_old_owner());
                assert_eq!(
                    fsm.report_rollback(true, true),
                    HandoverPhase::RolledBackVerified
                );
                assert!(!fsm.can_standby_run_side_effects());
            }
            2 => {
                // Synchronous CAS conflict resolved to rival candidate -> permanently FailClosed.
                assert_eq!(
                    fsm.commit_owner_swap(true, false, DurableCommitOutcome::CasConflict),
                    HandoverPhase::QuiescingOld
                );
                let rival = DurableOwnerRecord {
                    epoch: standby_epoch,
                    owner_candidate_id: cand_id + 1,
                    cas_version: pred_cas + 1,
                };
                assert_eq!(
                    fsm.resolve_durable_owner_record(rival),
                    DurableOwnerResolution::FailClosed
                );
                assert_eq!(fsm.phase(), HandoverPhase::FailedClosed);
                assert!(!fsm.can_standby_run_side_effects());
                assert!(!fsm.can_reactivate_old_owner());
            }
            _ => {
                // Quiesce timeout or rival receipt on commit fails closed immediately.
                let bad_receipt = DurableCommitReceipt {
                    epoch: standby_epoch,
                    candidate_id: cand_id + 7,
                    cas_version: pred_cas + 1,
                };
                assert_eq!(
                    fsm.commit_owner_swap(
                        true,
                        rng.next_bool(),
                        DurableCommitOutcome::Confirmed(bad_receipt),
                    ),
                    HandoverPhase::FailedClosed
                );
                assert!(!fsm.durable_owner_committed());
                assert!(!fsm.can_standby_run_side_effects());
            }
        }
        hasher.write_u8(fsm.phase().as_code());
    }

    hasher.finish()
}

fn run_plugin_api_and_installer_canary_soak_pass() -> u64 {
    let mut hasher = Fnv1a64::new();
    init_core_services();

    // Exhaustive scalar lease_policy checks.
    for bits in 0u8..16 {
        let same_reg = (bits & 1) != 0;
        let loaded = (bits & 2) != 0;
        let gen_ok = (bits & 4) != 0;
        let active = (bits & 8) != 0;
        let disp = lease_policy::lease_release_disposition(same_reg, loaded, gen_ok, active);
        let expected = if same_reg && loaded && gen_ok && active {
            lease_policy::LEASE_RELEASE_OK
        } else {
            lease_policy::LEASE_RELEASE_STALE
        };
        assert_eq!(disp, expected);
        hasher.write_u8(disp);
    }

    let tmp = tempfile::tempdir().expect("tempdir for bounded staging checks");

    for seed in 0..SOAK_SEEDS {
        let mut rng = SplitMix64::new(0x504C_5547_494E_0000 ^ seed.wrapping_mul(0x9e37_79b9));
        let canaries = SecretCanaries::from_rng(&mut rng, seed);

        // 1. plugin-api Contract, ContractDiagnostic, Blocker, BlockerSummary, surfaces::visible.
        assert!(is_valid_name(&format!("hexu.plugin-{seed}")));
        assert!(!is_valid_name(&format!("bad\x1bname-{seed}")));
        assert!(!is_valid_name(""));
        assert!(!lease_policy::is_valid_contract_version(0));
        assert!(lease_policy::is_valid_contract_version((seed as u32) + 1));

        let secret_contract: Contract<dyn HexuHomeService> =
            Contract::new(STATIC_CONTRACT_CANARY, (seed as u32 % 4) + 1);
        assert_surface_secret_free(
            "plugin_api::Contract",
            &secret_contract,
            &canaries,
            seed,
            &mut hasher,
        );
        assert!(secret_contract.to_string().contains(PLUGIN_REDACTED));
        let _ = HEXU_HOME;

        let cdiag = if seed % 2 == 0 {
            ContractDiagnostic::matched(1)
        } else {
            ContractDiagnostic::version_mismatch(2, Some(1))
        };
        assert_eq!(
            cdiag.disposition == ContractDisposition::Matched,
            cdiag.is_matched()
        );
        assert_surface_secret_free(
            "plugin_api::ContractDiagnostic",
            &cdiag,
            &canaries,
            seed,
            &mut hasher,
        );

        let pinned = rng.next_bool();
        let has_dep = rng.next_bool();
        let has_lease = rng.next_bool();
        let mut active_map = BTreeMap::new();
        let mut provider = ActiveInstance {
            pinned,
            required: BTreeSet::new(),
            leases: BTreeSet::new(),
        };
        if has_lease {
            provider.leases.insert(canaries.lease_secret.clone());
        }
        active_map.insert("target".to_owned(), provider);
        if has_dep {
            let mut consumer = ActiveInstance::default();
            consumer.required.insert("target".to_owned());
            active_map.insert(canaries.path_secret.clone(), consumer);
        }
        let summary = blocker_summary(&active_map, "target");
        assert_eq!(
            summary.can_unload(),
            lease_policy::can_unload_slot(pinned, usize::from(has_dep), usize::from(has_lease))
        );
        assert_surface_secret_free("BlockerSummary", &summary, &canaries, seed, &mut hasher);
        for b in blockers(&active_map, "target") {
            assert_surface_secret_free("Blocker", &b, &canaries, seed, &mut hasher);
            if matches!(b, Blocker::Lease(_) | Blocker::RequiredBy(_)) {
                assert!(b.to_string().contains(PLUGIN_REDACTED));
            }
        }

        let valid_slot_id = format!("hexu.slot.v1.status_bar.item_{seed}");
        let bad_slot_id = format!("hexu.slot.v1.status_bar.bad/{}", canaries.token);
        let supported = BTreeSet::from([Slot::StatusBar, Slot::Inspector]);
        let permitted = BTreeSet::from([Slot::StatusBar]);
        let vis = visible(
            [valid_slot_id.as_str(), bad_slot_id.as_str()],
            &supported,
            &permitted,
        );
        assert_eq!(
            vis,
            BTreeSet::from([Contribution {
                slot: Slot::StatusBar,
                key: format!("item_{seed}"),
            }])
        );

        // 2. Installer Args::parse, archive path depth/traversal, and multi-pattern secret redaction.
        let parsed_args = Args::parse(["--yes", "--no-launch", "--dir", "/opt/hexu"]).unwrap();
        assert!(parsed_args.yes && parsed_args.no_launch && parsed_args.dir.is_some());
        assert!(Args::parse(["--dir", "   "]).is_err());

        let mut deep_ok = PathBuf::new();
        for i in 0..MAX_EXTRACT_DEPTH {
            deep_ok.push(format!("d{i}"));
        }
        assert!(is_safe_archive_entry_path(&deep_ok));
        assert!(validate_archive_entry_path(&deep_ok).is_ok());
        let mut deep_bad = deep_ok.clone();
        deep_bad.push("overflow");
        assert!(!is_safe_archive_entry_path(&deep_bad));

        let secret_url = format!(
            "https://bot{seed}:{}@objects.githubusercontent.com/hexu.tar.gz?sig={}#frag",
            canaries.password, canaries.query_sig
        );
        let scrubbed_url = sanitize_url_for_error(&secret_url);
        assert_no_canary_in_text("sanitize_url_for_error", &scrubbed_url, &canaries, seed);
        assert!(scrubbed_url.contains("objects.githubusercontent.com/hexu.tar.gz"));

        let multi_secret_msg = format!(
            "fetch {secret_url} failed: token={} Authorization: Bearer {} client_secret={} cookie: {} api_key={}",
            canaries.token,
            canaries.lease_secret,
            canaries.password,
            canaries.query_sig,
            canaries.tag_secret
        );
        assert!(has_secret_pattern(&multi_secret_msg));
        let redacted = redact_secrets(&multi_secret_msg);
        assert_no_canary_in_text("redact_secrets", &redacted, &canaries, seed);
        assert!(redacted.contains(INSTALLER_REDACTED));

        let err = InstallerError::new("download", &multi_secret_msg).hint(format!(
            "check token={} and password={}",
            canaries.token, canaries.password
        ));
        assert_surface_secret_free("InstallerError", &err, &canaries, seed, &mut hasher);

        // 3. Bounded real-filesystem StagingDir checks on 16 deterministic seeds.
        if seed < 16 {
            let prefix = format!(".soak-stage-{seed}-");
            let staging = StagingDir::new_in(tmp.path(), &prefix).expect("create staging dir");
            let rel_path = Path::new("bin/hexu");
            staging
                .write_file(rel_path, format!("v{seed}").as_bytes(), 0o700)
                .expect("write staged file");
            assert!(
                staging
                    .write_file(Path::new("../escape.bin"), b"no", 0o600)
                    .is_err()
            );
            assert!(verify_staging_tree(staging.path()).is_ok());
            hasher.write_u64(seed);
        }
    }

    let stale = tmp.path().join(".soak-stale-orphan");
    std::fs::create_dir_all(&stale).unwrap();
    let removed = cleanup_stale_staging_dirs(tmp.path(), ".soak-stale-").unwrap();
    assert_eq!(removed, 1);
    assert!(!stale.exists());

    hasher.finish()
}

#[test]
fn soak_128_paseo_home_paths_utf8_unc_traversal_and_redacted_diagnostics() {
    let pass1 = run_paseo_home_soak_pass();
    let pass2 = run_paseo_home_soak_pass();
    assert_ne!(pass1, 0);
    assert_eq!(
        pass1, pass2,
        "paseo-home 128-seed soak FNV-1a replay diverged"
    );
}

#[test]
fn soak_128_network_backoff_pacer_clock_skew_and_retry_saturation() {
    let pass1 = run_network_backoff_pacer_soak_pass();
    let pass2 = run_network_backoff_pacer_soak_pass();
    assert_ne!(pass1, 0);
    assert_eq!(
        pass1, pass2,
        "network/backoff/pacer 128-seed soak FNV-1a replay diverged"
    );
}

#[test]
fn soak_128_updates_selection_adversarial_semver_prerelease_and_diagnostics() {
    let pass1 = run_updates_selection_soak_pass();
    let pass2 = run_updates_selection_soak_pass();
    assert_ne!(pass1, 0);
    assert_eq!(
        pass1, pass2,
        "updates-selection 128-seed soak FNV-1a replay diverged"
    );
}

#[test]
fn soak_128_updates_replacement_staging_backup_slots_rollback_and_handover() {
    let pass1 = run_updates_replacement_soak_pass();
    let pass2 = run_updates_replacement_soak_pass();
    assert_ne!(pass1, 0);
    assert_eq!(
        pass1, pass2,
        "updates-replacement 128-seed soak FNV-1a replay diverged"
    );
}

#[test]
fn soak_128_plugin_api_leases_blockers_and_installer_fs_secret_canaries() {
    let pass1 = run_plugin_api_and_installer_canary_soak_pass();
    let pass2 = run_plugin_api_and_installer_canary_soak_pass();
    assert_ne!(pass1, 0);
    assert_eq!(
        pass1, pass2,
        "plugin-api/installer 128-seed soak FNV-1a replay diverged"
    );
}

#[test]
fn soak_128_full_pipeline_two_pass_fnv1a_replay_determinism() {
    let run_all = || {
        let mut combined = Fnv1a64::new();
        combined.write_u64(run_paseo_home_soak_pass());
        combined.write_u64(run_network_backoff_pacer_soak_pass());
        combined.write_u64(run_updates_selection_soak_pass());
        combined.write_u64(run_updates_replacement_soak_pass());
        combined.write_u64(run_plugin_api_and_installer_canary_soak_pass());
        combined.finish()
    };
    let digest_pass_1 = run_all();
    let digest_pass_2 = run_all();
    assert_ne!(digest_pass_1, 0);
    assert_eq!(
        digest_pass_1, digest_pass_2,
        "full 128-seed Wave 5 installer soak pipeline replay diverged"
    );
}
