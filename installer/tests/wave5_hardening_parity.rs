#![forbid(unsafe_code)]
//! Wave 5 installer hardening and policy-parity integration suite (100% `--locked`).
//!
//! Exercises adversarial archive/staging/symlink-escape defenses, redirect allowlist
//! and protocol-downgrade gates, RFC 9110 `Retry-After` parsing/clamping, `hexu-network`
//! backoff/pacer policies, and Wave-5-proved `updates-selection`, `updates-replacement`,
//! `paseo-home`, and `plugin-api` policies available through `hexu-installer`'s locked
//! dependencies.

use hexu_home_api::{
    ConflictProbe, HomeEnvError, HomeEnvErrorKind, HomeEnvSource, HomeEnvVar, HomePlatform,
    HomeProbe, HomeResolutionDiagnostic, REDACTED_HOME_VALUE, env_policy as home_env_policy,
    resolve_home_env, sanitize_env_value,
};
use hexu_installer::{
    backoff::{BackoffPolicy, MIN_BACKOFF_DELAY},
    fs_ops::{
        InstallerError, MAX_EXTRACT_DEPTH, MAX_SYMLINK_HOPS, REDACTED as INSTALLER_REDACTED,
        StagingDir, cleanup_stale_staging_dirs, ensure_within_root, has_secret_pattern,
        is_safe_archive_entry_path, redact_secrets, sanitize_url_for_error,
        validate_archive_entry_path, verify_staging_tree,
    },
    init_core_services,
    net::{
        AttemptOutcome, HTTP_RETRY_BACKOFF, MAX_RETRY_AFTER_DELAY, PACKAGES_REPO,
        RedirectRejectReason, RetryClass, UI_REPO, check_response_byte_limit, clamp_retry_delay,
        classify_http_status, parse_retry_after_at, resolve_and_validate_redirect,
        resolve_ui_latest_fallback, run_retry_schedule_with, select_daemon_from_list,
        select_from_list, select_ui_from_lists, validate_redirect_target,
    },
};
use hexu_network::{
    BurstPacerConfig, ConnectBurstPacer, PaceDecision, pacer_policy, policy as net_policy,
};
use hexu_paseo_home_plugin::{
    PaseoHomePlugin,
    paths::{build_junction_reparse_buffer, merge_windows_path, non_blank, same_windows_path},
    paths_policy as home_paths_policy,
};
use hexu_plugin_api::{is_valid_name, lease_policy};
use hexu_updates_replacement_api::{
    BackupSlot, RETRY_DEADLINE_MS, RETRY_INTERVAL_MS, ReplacementState,
    handover::{
        DurableOwnerRecord, DurableOwnerResolution, DurableRecordStatus, HandoverPhase,
        TaggedOwnerEvidence, can_activate_standby, can_commit_owner_swap_with_receipt,
        can_reactivate_old_owner, can_report_rollback_fenced, can_standby_run_side_effects,
    },
};
use hexu_updates_replacement_plugin::{
    RenameFallbackAction, ReplacementPlatform, RollbackDisposition, StagingPathError,
    classify_posix_errno, classify_rollback_disposition, is_valid_numbered_backup_slot,
    plan_posix_rename_fallback, safe_rollback_state, staging_policy, validate_staging_pair,
};
use hexu_updates_selection_api::{
    ReleaseCandidate, ReleaseChannel, ReleaseComponent, TagRejectionReason,
    diagnostic_policy as sel_diag, inspect_candidate_for_component, is_safe_tag,
    select_component_release_with_summary,
};
use hexu_updates_selection_plugin::{UpdatesSelectionPlugin, component_policy as sel_comp_policy};
use serde_json::{Value as Json, json};
use std::{
    io::Cursor,
    path::{Path, PathBuf},
    time::Duration,
};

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
}

fn rel(tag: &str, draft: bool, prerelease: bool, assets: &[&str]) -> Json {
    json!({
        "tag_name": tag,
        "draft": draft,
        "prerelease": prerelease,
        "assets": assets.iter().map(|name| json!({ "name": name })).collect::<Vec<_>>(),
    })
}

#[test]
fn adversarial_archive_staging_depth_and_symlink_escape_hardening() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let staging = StagingDir::new_in(tmp.path(), ".wave5-stage-").expect("staging dir");

    // 1. Exact MAX_EXTRACT_DEPTH accepted; MAX_EXTRACT_DEPTH + 1 rejected fail-closed.
    let mut exact_depth = PathBuf::new();
    for i in 0..MAX_EXTRACT_DEPTH {
        exact_depth.push(format!("d{i}"));
    }
    assert!(is_safe_archive_entry_path(&exact_depth));
    assert!(validate_archive_entry_path(&exact_depth).is_ok());

    let mut too_deep = exact_depth.clone();
    too_deep.push("overflow");
    assert!(!is_safe_archive_entry_path(&too_deep));
    let err = validate_archive_entry_path(&too_deep).unwrap_err();
    assert_eq!(err.kind, "path_escape");

    // 2. Cross-platform adversarial path matrix rejected by archive validator & StagingDir.
    let unsafe_entries = [
        "",
        ".",
        "..",
        "./..",
        "a/../../outside",
        "/etc/shadow",
        "C:drive_relative.exe",
        "D:\\Windows\\System32\\cmd.exe",
        "\\\\server\\share\\payload",
        "nested\\backslash.bin",
        "ctrl\x07bell.bin",
        "del\x7fname.bin",
        "newline\ninject.bin",
    ];
    for raw in unsafe_entries {
        assert!(
            !is_safe_archive_entry_path(Path::new(raw)),
            "expected unsafe archive path rejection for {raw:?}"
        );
        assert!(
            staging
                .write_file(Path::new(raw), b"payload", 0o600)
                .is_err(),
            "StagingDir::write_file accepted unsafe path {raw:?}"
        );
    }

    // 3. O_CREAT | O_EXCL prevents silent overwrite, and write_file_from_reader cleans up on overflow.
    staging
        .write_file(Path::new("bin/hexu"), b"v1", 0o700)
        .expect("initial staged write");
    assert!(
        staging
            .write_file(Path::new("bin/hexu"), b"v2-overwrite", 0o700)
            .is_err()
    );
    assert_eq!(
        std::fs::read(staging.path().join("bin/hexu")).unwrap(),
        b"v1"
    );

    let oversize = vec![0xABu8; 4096];
    let mut reader = Cursor::new(oversize);
    let over_err = staging
        .write_file_from_reader(Path::new("bin/over"), &mut reader, 1024, 0o600)
        .unwrap_err();
    assert_eq!(over_err.kind, "response_too_large");
    assert!(!staging.path().join("bin/over").exists());

    // 4. Unix symlink-escape, multi-hop chain limit, cycle, dangling, and symlink-root checks.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        let outside_dir = tempfile::tempdir().expect("outside dir");
        let outside_file = outside_dir.path().join("outside.txt");
        std::fs::write(&outside_file, b"outside-secret").unwrap();

        // Symlinked staging root itself must fail closed.
        let root_link = tmp.path().join("root-symlink");
        symlink(staging.path(), &root_link).unwrap();
        assert_eq!(
            verify_staging_tree(&root_link).unwrap_err().kind,
            "path_escape"
        );
        assert_eq!(
            ensure_within_root(&root_link, Path::new("bin/hexu"))
                .unwrap_err()
                .kind,
            "path_escape"
        );

        // Escaping relative symlink and absolute symlink inside staging tree.
        let escape_stage = StagingDir::new_in(tmp.path(), ".wave5-esc-").unwrap();
        symlink("../../outside.txt", escape_stage.path().join("rel-escape")).unwrap();
        assert_eq!(
            verify_staging_tree(escape_stage.path()).unwrap_err().kind,
            "path_escape"
        );

        let abs_stage = StagingDir::new_in(tmp.path(), ".wave5-abs-").unwrap();
        symlink(&outside_file, abs_stage.path().join("abs-escape")).unwrap();
        assert_eq!(
            verify_staging_tree(abs_stage.path()).unwrap_err().kind,
            "path_escape"
        );

        // Symlinked intermediate parent directory must block write_file.
        let parent_link_stage = StagingDir::new_in(tmp.path(), ".wave5-plink-").unwrap();
        symlink(outside_dir.path(), parent_link_stage.path().join("sub")).unwrap();
        assert_eq!(
            parent_link_stage
                .write_file(Path::new("sub/pwn.bin"), b"nope", 0o600)
                .unwrap_err()
                .kind,
            "path_escape"
        );
        assert!(!outside_dir.path().join("pwn.bin").exists());

        // Cyclic symlink (a -> b -> a) rejected.
        let cycle_stage = StagingDir::new_in(tmp.path(), ".wave5-cyc-").unwrap();
        symlink("b", cycle_stage.path().join("a")).unwrap();
        symlink("a", cycle_stage.path().join("b")).unwrap();
        assert_eq!(
            verify_staging_tree(cycle_stage.path()).unwrap_err().kind,
            "path_escape"
        );

        // Symlink hop limit boundary: MAX_SYMLINK_HOPS passes, MAX_SYMLINK_HOPS + 1 fails.
        let hop_stage = StagingDir::new_in(tmp.path(), ".wave5-hop-").unwrap();
        hop_stage
            .write_file(Path::new("leaf.bin"), b"ok", 0o600)
            .unwrap();
        let mut prev = String::from("leaf.bin");
        for hop in 1..=MAX_SYMLINK_HOPS {
            let name = format!("hop_{hop}");
            symlink(&prev, hop_stage.path().join(&name)).unwrap();
            prev = name;
        }
        assert!(verify_staging_tree(hop_stage.path()).is_ok());

        let too_many = format!("hop_{}", MAX_SYMLINK_HOPS + 1);
        symlink(&prev, hop_stage.path().join(&too_many)).unwrap();
        assert_eq!(
            verify_staging_tree(hop_stage.path()).unwrap_err().kind,
            "path_escape"
        );
    }

    // 5. Stale staging dir cleanup removes matching prefix dirs without touching unrelated files.
    let stale = tmp.path().join(".wave5-stale-dir");
    let keep = tmp.path().join("keep-file.txt");
    std::fs::create_dir_all(&stale).unwrap();
    std::fs::write(stale.join("partial"), b"tmp").unwrap();
    std::fs::write(&keep, b"important").unwrap();
    let removed = cleanup_stale_staging_dirs(tmp.path(), ".wave5-stale-").unwrap();
    assert_eq!(removed, 1);
    assert!(!stale.exists());
    assert!(keep.exists());

    // 6. Parity with updates-replacement staging_policy & staging validators.
    assert!(
        validate_staging_pair(
            "/usr/local/bin/hexu",
            "/usr/local/bin/.hexu.stage",
            ReplacementPlatform::Posix
        )
        .is_ok()
    );
    assert_eq!(
        validate_staging_pair(
            "/usr/local/bin/hexu",
            "/tmp/.hexu.stage",
            ReplacementPlatform::Posix
        ),
        Err(StagingPathError::DifferentParentDirectory)
    );
    assert_eq!(
        validate_staging_pair(
            r"C:\Hexu\NUL.exe",
            r"C:\Hexu\hexu.stage",
            ReplacementPlatform::WindowsExe
        ),
        Err(StagingPathError::ReservedDeviceName)
    );
    assert_eq!(
        classify_rollback_disposition(false, true, true, false),
        RollbackDisposition::RestoreBackup
    );
    assert_eq!(
        classify_rollback_disposition(false, false, true, false),
        RollbackDisposition::FailClosedRetain
    );
    assert_eq!(
        staging_policy::plan_posix_fallback_code(
            staging_policy::ERRNO_CLASS_TEXT_FILE_BUSY,
            true,
            true
        ),
        staging_policy::FALLBACK_TWO_STEP_BACKUP
    );
    assert_eq!(
        plan_posix_rename_fallback(classify_posix_errno(18), false, false, 0),
        RenameFallbackAction::RestageInTargetDir
    );
    assert_eq!(
        plan_posix_rename_fallback(classify_posix_errno(4), true, true, RETRY_DEADLINE_MS - 1),
        RenameFallbackAction::Retry {
            delay_ms: RETRY_INTERVAL_MS
        }
    );
    assert!(is_valid_numbered_backup_slot(BackupSlot::Numbered(1), 10));
    assert!(!is_valid_numbered_backup_slot(BackupSlot::Numbered(0), 10));
    assert_ne!(
        safe_rollback_state(ReplacementState::InstallAfterMove, false),
        ReplacementState::Completed
    );
}

#[test]
fn redirect_allowlist_downgrade_protection_and_128_seed_secret_redaction() {
    let gh_origin = "https://github.com/hexuai/hexu-cli/releases/download/hexu-v1.0.0/hexu";

    // Allowed GitHub release & CDN redirects (including mixed case & protocol-relative).
    let allowed = [
        "https://objects.githubusercontent.com/github-production-release-asset/123",
        "https://release-assets.githubusercontent.com/bin/hexu",
        "https://API.GITHUB.COM/repos/hexuai/hexu-cli/releases",
        "https://codeload.github.com/hexuai/hexu-cli/tar.gz/v1",
        "https://cdn-east.githubusercontent.com/asset.tar.gz",
        "//objects.githubusercontent.com/asset.bin",
        "/hexuai/hexu-cli/releases/latest",
        "relative-asset.bin",
    ];
    for loc in allowed {
        assert!(
            validate_redirect_target(gh_origin, loc).is_ok(),
            "expected allowed redirect {loc:?}"
        );
        assert!(
            resolve_and_validate_redirect(gh_origin, loc).is_ok(),
            "expected resolved redirect {loc:?}"
        );
    }

    // Lookalike, suffix-confusion, and cross-origin hijack targets fail closed.
    let disallowed_hosts = [
        "https://evilgithub.com/payload",
        "https://github.com.attacker.test/payload",
        "https://evil-githubusercontent.com/payload",
        "https://objects.githubusercontent.com.attacker.test/payload",
        "https://.githubusercontent.com/payload",
        "https://-bad.githubusercontent.com/payload",
        "https://bad-.githubusercontent.com/payload",
        "https://a..b.githubusercontent.com/payload",
        "//attacker.test/payload",
    ];
    for loc in disallowed_hosts {
        let reason = validate_redirect_target(gh_origin, loc).unwrap_err();
        assert!(
            matches!(
                reason,
                RedirectRejectReason::DisallowedHost | RedirectRejectReason::InvalidUrl
            ),
            "unexpected reason {reason:?} for {loc:?}"
        );
    }

    // Non-GitHub mirror origin cannot jump to GitHub allowlist (same-host only).
    assert_eq!(
        validate_redirect_target(
            "https://mirror.example/releases/hexu",
            "https://objects.githubusercontent.com/asset"
        ),
        Err(RedirectRejectReason::DisallowedHost)
    );
    assert!(
        validate_redirect_target(
            "https://mirror.example/releases/hexu",
            "https://MIRROR.EXAMPLE/files/hexu"
        )
        .is_ok()
    );

    // HTTPS -> HTTP downgrade rejected; HTTP -> HTTPS upgrade permitted on same host.
    assert_eq!(
        validate_redirect_target(gh_origin, "http://github.com/hexuai/hexu"),
        Err(RedirectRejectReason::SchemeDowngrade)
    );
    assert_eq!(
        validate_redirect_target(gh_origin, "http://objects.githubusercontent.com/asset"),
        Err(RedirectRejectReason::SchemeDowngrade)
    );
    assert!(
        validate_redirect_target(
            "http://127.0.0.1:8080/asset",
            "https://127.0.0.1:8443/asset"
        )
        .is_ok()
    );

    // Embedded credentials, non-HTTP schemes, and CRLF/control smuggling rejected.
    assert_eq!(
        validate_redirect_target(gh_origin, "https://user:pass@github.com/asset"),
        Err(RedirectRejectReason::EmbeddedCredentials)
    );
    assert_eq!(
        validate_redirect_target(gh_origin, "file:///etc/passwd"),
        Err(RedirectRejectReason::DisallowedScheme)
    );
    assert_eq!(
        validate_redirect_target(gh_origin, "javascript:alert(1)"),
        Err(RedirectRejectReason::DisallowedScheme)
    );
    assert_eq!(
        validate_redirect_target(gh_origin, "data:text/plain,evil"),
        Err(RedirectRejectReason::DisallowedScheme)
    );
    assert_eq!(
        validate_redirect_target(gh_origin, "https://github.com/a\r\nX-Inject: 1"),
        Err(RedirectRejectReason::InvalidUrl)
    );
    assert_eq!(
        validate_redirect_target(gh_origin, ""),
        Err(RedirectRejectReason::InvalidUrl)
    );

    // 128-seed adversarial canary secret redaction across InstallerError & URL/token scrubbers.
    for seed in 0u64..128 {
        let mut rng = SplitMix64::new(0x494E_5354_0000_0000 ^ seed.wrapping_mul(0x9e37_79b9));
        let user = format!("u{:08x}", rng.next_u64() as u32);
        let pass = format!("PASS_{:016x}", rng.next_u64());
        let qtok = format!("QTOK_{:016x}", rng.next_u64());
        let pat = format!("ghp_{:016x}ABCD", rng.next_u64());
        let bearer = format!("eyJ{:016x}.sig", rng.next_u64());

        let url = format!("https://{user}:{pass}@objects.githubusercontent.com/bin?sig={qtok}");
        let scrubbed_url = sanitize_url_for_error(&url);
        assert!(!scrubbed_url.contains(&pass));
        assert!(!scrubbed_url.contains(&qtok));
        assert!(scrubbed_url.contains("objects.githubusercontent.com/bin"));

        let raw_msg = format!(
            "download failed for {url} token={pat} Authorization: Bearer {bearer} client_secret={pass}"
        );
        assert!(has_secret_pattern(&raw_msg));
        let redacted = redact_secrets(&raw_msg);
        assert!(!redacted.contains(&pass), "seed={seed}: {redacted}");
        assert!(!redacted.contains(&qtok), "seed={seed}: {redacted}");
        assert!(!redacted.contains(&pat), "seed={seed}: {redacted}");
        assert!(!redacted.contains(&bearer), "seed={seed}: {redacted}");
        assert!(redacted.contains(INSTALLER_REDACTED));

        let err = InstallerError::new("download", &raw_msg).hint(format!("retry with {pat}"));
        let rendered = err.to_string();
        assert!(!rendered.contains(&pass));
        assert!(!rendered.contains(&qtok));
        assert!(!rendered.contains(&pat));
        assert!(!rendered.contains(&bearer));
    }
}

#[test]
fn rfc9110_retry_after_clamping_http_status_and_network_pacer_policy_parity() {
    // 1. RFC 9110 Retry-After delta-seconds and IMF-fixdate edge cases.
    let now = 1_709_208_000u64; // 2024-02-29 12:00:00 UTC (leap day)
    assert_eq!(parse_retry_after_at("0", now), Some(Duration::ZERO));
    assert_eq!(
        parse_retry_after_at("  45  ", now),
        Some(Duration::from_secs(45))
    );
    assert_eq!(
        parse_retry_after_at("999999999999999999999999999999", now),
        Some(Duration::from_secs(u64::MAX))
    );
    assert_eq!(
        parse_retry_after_at("Thu, 29 Feb 2024 12:00:15 GMT", now),
        Some(Duration::from_secs(15))
    );
    assert_eq!(
        parse_retry_after_at("Thu, 29 Feb 2024 11:59:00 GMT", now),
        Some(Duration::ZERO)
    );
    // Century leap-year rules: 2000-02-29 valid, 2100-02-29 invalid.
    assert!(parse_retry_after_at("Tue, 29 Feb 2000 00:00:00 GMT", 0).is_some());
    assert_eq!(
        parse_retry_after_at("Mon, 29 Feb 2100 00:00:00 GMT", now),
        None
    );
    // Invalid dates, times, weekdays, and pre-1970 timestamps rejected.
    for bad in [
        "",
        "   ",
        "-5",
        "12.5",
        "Thu, 31 Apr 2024 12:00:00 GMT",
        "Thu, 29 Feb 2023 12:00:00 GMT",
        "Thu, 29 Feb 2024 24:00:00 GMT",
        "Thu, 29 Feb 2024 12:60:00 GMT",
        "Foo, 29 Feb 2024 12:00:00 GMT",
        "Wed, 31 Dec 1969 23:59:59 GMT",
        "Thu, 29 Feb 2024 12:00:00 UTC",
    ] {
        assert_eq!(parse_retry_after_at(bad, now), None, "bad={bad:?}");
    }

    // 2. 128-seed Retry-After clamping strictly within [MIN_BACKOFF_DELAY, effective_cap(max_delay)].
    let mut rng = SplitMix64::new(0x5246_4339_3131_3000);
    for _ in 0..128 {
        let backoff_ms = rng.next_u64() % 60_000;
        let max_ms = match rng.next_u64() % 5 {
            0 => 0,
            1 => 1,
            2 => 500,
            3 => 30_000,
            _ => 120_000,
        };
        let retry_after = match rng.next_u64() % 4 {
            0 => None,
            1 => Some(Duration::ZERO),
            2 => Some(Duration::from_secs(rng.next_u64() % 600)),
            _ => Some(Duration::from_secs(u64::MAX / 2)),
        };
        let max_delay = Duration::from_millis(max_ms);
        let eff_cap = max_delay.max(MIN_BACKOFF_DELAY);
        let clamped = clamp_retry_delay(Duration::from_millis(backoff_ms), retry_after, max_delay);
        assert!(clamped >= MIN_BACKOFF_DELAY);
        assert!(clamped <= eff_cap);
    }
    assert_eq!(
        clamp_retry_delay(
            Duration::from_millis(250),
            Some(Duration::from_secs(3_600)),
            HTTP_RETRY_BACKOFF.max_delay,
        ),
        MAX_RETRY_AFTER_DELAY
    );

    // 3. Exhaustive HTTP status parity with hexu_network::policy (0..=1000).
    for status in 0u16..=1000 {
        let expected_retryable = status <= 599
            && net_policy::is_retryable_error_kind(net_policy::ERROR_KIND_HTTP, status);
        assert_eq!(
            classify_http_status(status) == RetryClass::Retryable,
            expected_retryable,
            "status={status}"
        );
    }
    assert!(check_response_byte_limit(100, 100));
    assert!(!check_response_byte_limit(101, 100));

    // 4. hexu-network pacer_policy + live ConnectBurstPacer fairness & clock-skew parity.
    assert_eq!(pacer_policy::clamp_pacer_jitter_bps(0), 0);
    assert_eq!(
        pacer_policy::clamp_pacer_jitter_bps(u16::MAX),
        pacer_policy::MAX_PACER_JITTER_BPS
    );
    assert_eq!(pacer_policy::refill_elapsed_ms(100, 200), 0);
    assert_eq!(pacer_policy::refill_elapsed_ms(200, 200), 0);
    assert_eq!(pacer_policy::refill_elapsed_ms(350, 200), 150);
    assert_eq!(
        pacer_policy::clamped_burst_tokens(u64::MAX - 5, 100, u64::MAX),
        u64::MAX
    );
    assert_eq!(pacer_policy::clamped_burst_tokens(50, 100, 40), 40);
    assert!(!pacer_policy::fair_grant_permitted(0, 0, 0));
    assert!(pacer_policy::fair_grant_permitted(1, 2, 2));
    assert!(!pacer_policy::fair_grant_permitted(1, 3, 2));

    let cfg = BurstPacerConfig::new(2, 10).with_jitter_bps(u16::MAX);
    assert_eq!(cfg.jitter_bps, pacer_policy::MAX_PACER_JITTER_BPS);
    let mut pacer = ConnectBurstPacer::new(cfg);
    assert_eq!(pacer.try_acquire_for(1_000, 1), PaceDecision::Allow);
    assert_eq!(pacer.try_acquire_for(1_000, 1), PaceDecision::Allow);
    assert!(matches!(
        pacer.try_acquire_for(1_000, 2),
        PaceDecision::DelayMs(ms) if ms > 0
    ));
    // Backward clock jump must not mint tokens or panic.
    assert!(matches!(
        pacer.try_acquire_for(500, 2),
        PaceDecision::DelayMs(ms) if ms > 0
    ));
    // After 1 token refills (1000ms for 10/10s), ahead target 1 defers fairly to waiting target 2.
    assert!(matches!(
        pacer.try_acquire_for(2_000, 1),
        PaceDecision::DelayMs(ms) if ms > 0
    ));
    assert_eq!(pacer.try_acquire_for(2_000, 2), PaceDecision::Allow);

    // 5. 64-seed deterministic retry schedule replay with Retry-After and FailFast.
    for seed in 0u64..64 {
        let policy = BackoffPolicy {
            initial_delay: Duration::from_millis(50),
            max_delay: Duration::from_secs(5),
            max_attempts: Some(4),
            jitter_ratio_bps: 2_000,
        };
        let run = || {
            let mut sleeps = Vec::new();
            let res: Result<u32, &'static str> = run_retry_schedule_with(
                policy,
                seed,
                |attempt| {
                    if seed % 4 == 0 && attempt == 1 {
                        AttemptOutcome::FailFast("fatal-403")
                    } else if attempt == (seed % 4) as u32 {
                        AttemptOutcome::Ok(attempt)
                    } else {
                        AttemptOutcome::Retryable {
                            error: "transient-429",
                            retry_after: Some(Duration::from_secs(seed % 12)),
                        }
                    }
                },
                |d| {
                    assert!(d >= MIN_BACKOFF_DELAY && d <= policy.max_delay);
                    sleeps.push(d);
                },
            );
            (res, sleeps)
        };
        assert_eq!(run(), run(), "seed={seed} replay diverged");
    }
}

#[test]
fn wave5_updates_selection_paseo_home_plugin_and_handover_parity() {
    init_core_services();
    init_core_services(); // idempotent initialization

    // 1. updates-selection diagnostic_policy & component_policy parity with installer::net helpers.
    for bits in 0u8..128 {
        let is_draft = (bits & 1) != 0;
        let has_asset = (bits & 2) != 0;
        let is_pre = (bits & 4) != 0;
        let allow_pre = (bits & 8) != 0;
        let tag_safe = (bits & 16) != 0;
        let track_ok = (bits & 32) != 0;
        let ver_ok = (bits & 64) != 0;
        let code = sel_diag::classify_candidate_rejection(
            is_draft, has_asset, is_pre, allow_pre, tag_safe, track_ok, ver_ok,
        );
        if tag_safe {
            assert_eq!(
                sel_comp_policy::candidate_eligible_for_track(
                    is_draft, has_asset, is_pre, allow_pre, track_ok, ver_ok,
                ),
                code == sel_diag::CANDIDATE_ACCEPTED
            );
        }
    }
    assert!(sel_diag::summary_counts_consistent(
        usize::MAX,
        10,
        usize::MAX - 10
    ));
    assert!(!sel_diag::summary_counts_consistent(5, 6, usize::MAX));
    assert!(sel_comp_policy::is_valid_build_suffix_digit_start(b'1', 1));
    assert!(!sel_comp_policy::is_valid_build_suffix_digit_start(b'0', 1));
    assert!(!sel_comp_policy::is_valid_build_suffix_digit_start(
        b'9', 21
    ));

    let cli_list = vec![
        rel("hexu-v2.0.0", true, false, &["hexu-linux-x64"]),
        rel("hexu-v1.9.0", false, true, &["hexu-linux-x64"]),
        rel("hexu-v1.5.0-01", false, false, &["hexu-linux-x64"]),
        rel("../evil", false, false, &["hexu-linux-x64"]),
        rel("hexu-v1.4.0-2", false, false, &["hexu-linux-x64"]),
        rel("hexu-v1.4.0-1", false, false, &["hexu-linux-x64"]),
    ];
    let installer_pick = select_from_list(&cli_list, "hexu-linux-x64", "cli");
    let raw_cands: Vec<ReleaseCandidate<'_>> = cli_list
        .iter()
        .map(|j| ReleaseCandidate {
            tag: j["tag_name"].as_str().unwrap(),
            draft: j["draft"] == true,
            prerelease: j["prerelease"] == true,
            has_required_asset: true,
        })
        .collect();
    let (summary_pick, summary) = select_component_release_with_summary(
        &raw_cands,
        ReleaseChannel::Stable,
        ReleaseComponent::Cli,
    );
    assert_eq!(installer_pick, Some("hexu-v1.4.0-2"));
    assert_eq!(installer_pick, summary_pick);
    assert!(summary.counts_consistent());
    assert_eq!(summary.rejected_draft, 1);
    assert_eq!(summary.rejected_prerelease_on_stable, 1);
    assert_eq!(summary.rejected_malformed_tag, 1);
    assert_eq!(summary.rejected_unsafe_tag, 1);
    assert_eq!(
        inspect_candidate_for_component(
            raw_cands[2],
            ReleaseChannel::Stable,
            ReleaseComponent::Cli
        ),
        Err(TagRejectionReason::MalformedComponentTag)
    );
    assert!(!is_safe_tag("../evil"));

    // UI cross-repo ranking & fallback routing parity.
    let pkg_list = vec![rel(
        "hexu-packages-v1.3.0",
        false,
        false,
        &["hexu-ui-macos.dmg"],
    )];
    let ui_list = vec![rel("hexu-ui-v1.2.0", false, false, &["hexu-ui-macos.dmg"])];
    let chosen_ui = select_ui_from_lists(&pkg_list, &ui_list, "hexu-ui-macos.dmg").unwrap();
    assert_eq!(chosen_ui.repo, PACKAGES_REPO);
    assert_eq!(chosen_ui.tag, "hexu-packages-v1.3.0");

    // NotFound in packages repo falls back to legacy UI repo; IntegrityError surfaces immediately.
    let fallback = resolve_ui_latest_fallback(
        "hexu-ui-macos.dmg",
        "hexu-ui-v1.3.0",
        |repo, _tag, _asset| {
            if repo == PACKAGES_REPO {
                Ok(None)
            } else {
                Ok(Some("0".repeat(64)))
            }
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(fallback.repo, UI_REPO);

    let integrity_err = resolve_ui_latest_fallback(
        "hexu-ui-macos.dmg",
        "hexu-ui-v1.3.0",
        |_repo, _tag, _asset| Err(InstallerError::new("checksum", "hash mismatch")),
    )
    .unwrap_err();
    assert_eq!(integrity_err.kind, "checksum");

    // Daemon selection honors canonical server track over legacy v* track.
    let daemon_list = vec![
        rel("v9.0.0", false, false, &["hexu-server-linux-x64"]),
        rel(
            "hexu-server-v1.1.0",
            false,
            false,
            &["hexu-server-linux-x64"],
        ),
    ];
    let chosen_daemon = select_daemon_from_list(
        &daemon_list,
        &[
            "hexu-server-linux-x64".to_owned(),
            "hexud-linux-x64".to_owned(),
        ],
    )
    .unwrap();
    assert_eq!(chosen_daemon.tag, "hexu-server-v1.1.0");
    let _ = UpdatesSelectionPlugin;

    // 2. paseo-home & hexu-home-api env_policy + paths_policy + redacted diagnostics parity.
    assert_eq!(
        home_env_policy::env_value_disposition(true, true, true),
        home_env_policy::ENV_DISPOSITION_CONTAINS_NUL
    );
    assert_eq!(
        home_env_policy::select_home_source_code(false, true, true),
        home_env_policy::HOME_SOURCE_PASEO_HOME
    );
    assert_eq!(sanitize_env_value(" /opt/hexu "), Ok("/opt/hexu"));
    assert_eq!(
        resolve_home_env(Some("/bad\x1b[31m"), Some("/good"), Some("/home/u")).unwrap_err(),
        HomeEnvError::new(HomeEnvVar::HexuHome, HomeEnvErrorKind::ContainsControlChar)
    );
    let canary = "INSTALLER_HOME_CANARY_9821";
    let diag = HomeResolutionDiagnostic::evaluate_env(
        HomePlatform::Unix,
        Some(&format!("/srv/{canary}")),
        None,
        Some("/users/u"),
        HomeProbe {
            server_paseo_present: true,
            ..HomeProbe::default()
        },
        ConflictProbe::default(),
    );
    assert!(diag.allows_write());
    assert_eq!(diag.env_source(), Some(HomeEnvSource::HexuHome));
    assert!(!diag.to_string().contains(canary));
    assert!(diag.to_string().contains(REDACTED_HOME_VALUE));

    assert!(home_paths_policy::is_valid_windows_path_entry_flags(
        true, false, false
    ));
    assert!(!home_paths_policy::is_valid_windows_path_entry_flags(
        true, false, true
    ));
    assert!(home_paths_policy::is_valid_junction_target_flags(
        false, false, false, true
    ));
    assert!(!home_paths_policy::is_valid_junction_target_flags(
        false, true, false, true
    ));
    assert_eq!(non_blank(Some("val\0nul")), None);
    assert_eq!(merge_windows_path(r"C:\Bin", r"D:\Hexu;C:\Inject"), None);
    assert!(same_windows_path(r"\\?\C:\Hexu\Bin\", r"c:/hexu/bin"));
    assert!(build_junction_reparse_buffer(r"C:\Users\Alice\.paseo").is_ok());
    assert!(build_junction_reparse_buffer(r"\\server\share\paseo").is_err());
    let _ = PaseoHomePlugin;

    // 3. plugin-api lease_policy & handover fence invariants.
    assert!(is_valid_name("hexu.installer-v1"));
    assert!(!is_valid_name("bad\tname"));
    assert_eq!(
        lease_policy::lease_release_disposition(true, true, true, false),
        lease_policy::LEASE_RELEASE_STALE
    );
    assert!(lease_policy::can_unload_slot(false, 0, 0));
    assert!(!lease_policy::can_unload_slot(true, 0, 0));

    assert!(can_commit_owner_swap_with_receipt(
        true, false, 1, 2, 77, 10, 2, 77, 11,
    ));
    assert!(!can_commit_owner_swap_with_receipt(
        true, false, 1, 2, 77, 10, 2, 99, 11, // rival candidate
    ));
    assert!(!can_commit_owner_swap_with_receipt(
        true, true, 1, 2, 77, 10, 2, 77, 11, // quiesce timed out
    ));
    assert!(!can_activate_standby(
        HandoverPhase::OwnerSwapCommitted.as_code(),
        true,
        false
    ));
    assert!(can_activate_standby(
        HandoverPhase::OwnerSwapCommitted.as_code(),
        true,
        true
    ));
    assert!(!can_standby_run_side_effects(
        HandoverPhase::OwnerSwapCommitted.as_code(),
        true,
        true
    ));
    assert!(can_standby_run_side_effects(
        HandoverPhase::StandbyActive.as_code(),
        true,
        true
    ));
    let bare_old_record = DurableOwnerRecord {
        epoch: 1,
        owner_candidate_id: 1,
        cas_version: 10,
    };
    assert_eq!(
        bare_old_record.resolve_for(1, 2, 77, 10),
        DurableOwnerResolution::PendingFenceRequired
    );
    // Raw bumped-CAS tuple stays fail-closed (PendingFenceRequired), never OldStillOwnsFenced.
    let raw_bumped_old_record = DurableOwnerRecord {
        epoch: 1,
        owner_candidate_id: 1,
        cas_version: 11,
    };
    assert_eq!(
        raw_bumped_old_record.resolve_for(1, 2, 77, 10),
        DurableOwnerResolution::PendingFenceRequired
    );
    // In-flight Claiming stays fenced; mismatched Aborted fails closed; matching Aborted authorizes rollback.
    let claiming_evidence = TaggedOwnerEvidence {
        status: DurableRecordStatus::Claiming,
        owner_epoch: 1,
        owner_candidate_id: 1,
        cas_version: 11,
        attempt_epoch: 2,
        attempt_candidate_id: 77,
        attempt_predecessor_cas_version: 10,
    };
    assert_eq!(
        claiming_evidence.resolve_for(1, 2, 77, 10),
        DurableOwnerResolution::PendingFenceRequired
    );
    let aborted_evidence = TaggedOwnerEvidence {
        status: DurableRecordStatus::Aborted,
        ..claiming_evidence
    };
    assert_eq!(
        aborted_evidence.resolve_for(1, 2, 77, 10),
        DurableOwnerResolution::OldStillOwnsFenced
    );
    assert_eq!(
        TaggedOwnerEvidence {
            attempt_candidate_id: 99,
            ..aborted_evidence
        }
        .resolve_for(1, 2, 77, 10),
        DurableOwnerResolution::FailClosed
    );
    assert_eq!(
        TaggedOwnerEvidence {
            status: DurableRecordStatus::Committed,
            owner_epoch: 2,
            owner_candidate_id: 77,
            cas_version: 11,
            attempt_epoch: 2,
            attempt_candidate_id: 77,
            attempt_predecessor_cas_version: 10,
        }
        .resolve_for(1, 2, 77, 10),
        DurableOwnerResolution::StandbyWins
    );
    assert!(!can_reactivate_old_owner(false, true, false));
    assert!(can_reactivate_old_owner(false, false, true));
    assert!(!can_report_rollback_fenced(false, false, true, false, true));
    assert!(can_report_rollback_fenced(false, false, true, true, true));
}
